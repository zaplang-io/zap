---
title: http response/request bodies gain a bytes accessor; streaming composes over a core io reader backend (deferred)
status: Locked
issue: 2001
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http` bodies as bytes, and the streaming surface

**Status:** Locked

## Context

`http.body(resp)` and `http.req_body(req)` returned `str` holding the raw wire
bytes, with no UTF-8 validation (zaplang-io/zap#2001). A binary response (an
image, a gzip stream, a `multipart/form-data` part) became an invalid-UTF-8
`str` whose `len()` — a code-point count — did not equal the byte length, so a
body with bytes `>= 0x80` could not be measured or sliced correctly, and it was
not assignable to a `bytes` binding (`error[ZAP4001]: cannot assign value of
type str to bytes`). CPython exposes `HTTPResponse.read()` → `bytes` and a
streaming reader (`readinto`/`readline`/iteration) plus `request(body=...)`
accepting bytes / files / iterables.

`str` and `bytes` share one runtime object in Zap — `{i64 len; data[]}`, built
by `zap_str_new` for both — so the byte/code-point distinction is entirely a
compile-time `Ty`. The response/request body is already stored as that buffer
(`zap_str_new(rbody, rbody_len)`), with the correct byte length.

## Decision

1. **Add a `bytes` accessor beside the `str` one**, rather than changing `body`
   to `bytes` with a charset decode:
   - `http.body_bytes(resp) -> bytes`
   - `http.req_body_bytes(req) -> bytes`

   Both return the *same* underlying body buffer as `body` / `req_body`, retyped
   `bytes`, so `len()` is byte-accurate and the value flows into `list[bytes]` /
   `dict[.., bytes]` with the right element kind (#1074). The `str` accessors are
   unchanged (raw bytes as text, no validation — the documented existing
   behaviour), so no caller breaks and text users pay no decode cost. The runtime
   change is zero: the lowering reuses `zap_http_body` / `zap_http_req_body` and
   types the result `Ty::Bytes`.

   *Rejected:* changing `body` to `bytes` with charset decode — it breaks every
   existing caller, forces a decode cost and a charset guess on the common text
   path, and loses the "raw wire text" escape hatch.

2. **A binary request body already round-trips** (bytes `>= 0x80`, embedded NUL)
   with a correct `Content-Length` — the client (#2206 `http_bytes_body`) and now
   the `http_body_bytes_high` golden exercise both directions through the bytes
   accessors.

## Deferred: the streaming reader/writer and incremental server body read

The acceptance's "streaming response reader and request writer composing with
`io` reader/writer handles" and "the server reading a request body
incrementally" are **deferred to a focused follow-up** (filed under epic #1972),
not worked around here. Reason: Zap's `io` buffered reader (`io.reader` /
`io.readn` / `io.readall` / `io.lines`) is **strictly fd-backed** — it reads with
a syscall on an `int` fd and cannot (a) decrypt a TLS session (an `SSL*`, not an
fd) nor (b) apply HTTP body framing (Content-Length / chunked) on top. A
pull-based `http.body_reader(resp)` that composes with `io`, and an incremental
`http.req_body_reader(req)`, therefore require a **non-fd, callback/buffer-backed
buffered-reader backend in the core `io` runtime** — a core stdlib capability
gap, not an `http` defect. Per the workspace golden rule (a core defect exposed
by library work is reported in `zaplang-io/zap` and not worked around), this is
reported and left for a slice that adds the `io` backend, after which the `http`
streaming surface is a thin composition over it. The bytes accessors above fully
satisfy the issue's binary round-trip acceptance in the meantime.
