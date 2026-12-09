---
title: http/net failures are OSError-family; HTTP protocol faults are HTTPError ⊂ OSError; TimeoutError ⊂ OSError
status: Locked
issue: 1992
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# The http/net error hierarchy

**Status:** Locked

## Context

Connection refused, DNS failure, reset and every send/read error in `net` and
`http` went through `zap_net_panic`, which raised a bare `Exception`, so `except
OSError` missed them (zaplang-io/zap#1992) — unlike CPython, where these are
`OSError` subclasses. HTTP protocol faults (bad status line, truncated or
malformed body, invalid framing) also raised a bare `Exception` with no dedicated
type, and `TimeoutError` sat directly under `Exception` rather than under
`OSError`.

## Decision

- **Transport failures are `OSError`.** `zap_io_panic` (the shared net/http I/O
  failure path: connect, DNS resolve, accept, send, recv) now raises `OSError`
  instead of a bare `Exception`. This is the shared helper, so plain `net` socket
  errors become `OSError` too — matching CPython, where `socket` errors are
  `OSError`.
- **`TimeoutError` ⊂ `OSError`.** Moved under `OSError` (CPython parity:
  `TimeoutError`/`socket.timeout` is an `OSError`), so an I/O deadline is caught
  by `except OSError` as well as `except TimeoutError`.
- **HTTP protocol faults are `HTTPError` ⊂ `OSError`** (new type, id 33). The
  client raises `HTTPError` for a non-HTTP/invalid status line, an empty reply, a
  truncated body, a malformed chunked body, or an invalid/over-long framing
  header — a layer-7 fault distinct from a socket error. It is placed under
  `OSError` (urllib `URLError` ⊂ `OSError` style, rather than CPython
  `http.client`'s `HTTPException` ⊂ `Exception`) so a single `except OSError`
  catches every network-layer failure, while `except HTTPError` selects just the
  protocol faults. `ResponseTooLargeError` already lived under `OSError` and is
  unchanged.

So the resulting hierarchy under `Exception` is: `OSError` ⊃ { `TimeoutError`,
`HTTPError`, `ResponseTooLargeError`, the filesystem errors }.

`except ConnectionError` is still not a known type (Zap has no `ConnectionError`
tier); `except OSError` is the portable catch. Adding finer connection subtypes
(`ConnectionRefusedError`, …) is a possible future refinement and is not required
by this decision.

## Where it is wired

`crates/codegen/src/zaprt.c` — new `ZAP_EXC_HTTP_ERROR = 33`; `zap_exception_parent`
puts `HTTPError`/`TimeoutError` under `OSError`. `crates/ir/src/lower.rs` and
`crates/sema/src/lib.rs` — `HTTPError` recognized as a built-in exception
(raiseable, nameable in `except`, classified `OSError`-family).
`crates/codegen/src/runtime/net_http.inc.c` — `zap_io_panic` fallback →
`OSError`. `crates/codegen/src/runtime/crypto_jose.inc.c` — `zap_http_proto_panic`
raises `HTTPError`; the client framer routes its protocol faults through it
(transport read/send errors stay on `zap_io_panic` → `OSError`).

## Verification

`crates/sema/tests/http_error_exception_1992.rs` (runs on a host `cargo test`)
pins that `HTTPError` is raiseable, nameable, and `OSError`-family, and that the
client's failures are catchable as `OSError`. The `http_err_connection_refused`
and `http_err_protocol_hierarchy` goldens pin the runtime behaviour (a refused
connect is caught by `except OSError`; a protocol fault is caught by both `except
HTTPError` and `except OSError`) on the full CI matrix. The fragment compiles
clean (`-fsyntax-only`, `-Wall -Wextra`).
