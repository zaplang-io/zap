---
title: http argument types are checked; handles stay opaque bytes for now (nominal Response/Request deferred)
status: Locked
issue: 1990
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# Argument type-checking for the `http` facet

**Status:** Locked

## Context

`crates/sema/src/modules/http.rs` checked only argument *counts*. Every response
handle, request handle and connection was typed `bytes`, and the client/server
arguments were not type-checked at all (zaplang-io/zap#1990), so

```zap
http.get(123)                 # int URL
http.get("http://a/", "x")    # str where a headers dict is expected
http.get("http://a/", {"a": 1})  # dict[str, int] headers
http.status("nope")           # str where a response handle is expected
http.respond(conn, "200", 5)  # str status, int body
```

all passed sema and reached the runtime, where a scalar mismatch fails LLVM
verification (an internal compiler error) and a pointer mismatch reads the wrong
object.

## Decision

1. **Every `http` argument is type-checked** (positional and keyword), against a
   per-function signature: `str` URLs/paths/names/methods, `int64`
   status/port/timeout, a `str`-or-`bytes` body, a `dict[str, str]` headers map,
   and the opaque handle type for a response/request/connection argument. A
   mismatch is a compile-time `ZAP4021` (positional) / `ZAP4022` (keyword) error.
   An empty or unknown-valued dict is accepted as headers; a non-dict or a
   non-`str`-valued dict is rejected.

2. **Handles stay opaque `bytes` for v1.** Response and request handles (and the
   `net`/`tls` connection) remain typed `bytes`, as the `crypto`/`sync`
   opaque-handle pattern (D-0061). The type-checking above catches every scalar,
   dict and body mismatch — i.e. the cases that crash the compiler or read the
   wrong object. What it does **not** yet catch is a `bytes` value masquerading as
   a handle (`http.status(b"abc")`) or one handle kind used for another
   (`http.method(resp)`), because all three share the `bytes` type.

## Deferred (a recorded design decision, not dropped work)

Giving responses, requests and connections **distinct nominal types**
(`http.Response` / `http.Request`, connections typed as the `net`/`tls` handle)
so a `bytes` cannot masquerade as a handle — and **deciding whether those types
carry methods** (`resp.status`, `resp.read()`, Python's object shape) — is the
remaining half of #1990. It is a type-system + lowering/codegen change (the
handles currently erase to pointers), and #1998 (server response surface), #1999
(header access) and #2001 (bytes/streaming bodies) build on the chosen shape, so
it is sequenced as its own change with the method-shape decision made explicitly
there rather than bundled into this argument-checking fix. This ADR records the
intended direction: **opaque nominal handle types, constructed only by the
`http`/`net`/`tls` functions, with the method-vs-free-function surface decided
alongside #1998/#1999/#2001.**

**Follow-up (#2483):** the opaque nominal types landed as `http.Response`,
`http.Request` and `http.ResponseWriter`, and the connection argument is now a
`net.Socket` / `tls.Conn` only. They stay free-function handles; see
[2483-opaque-native-handles.md](2483-opaque-native-handles.md).

## Verification

`crates/sema/tests/http_arg_types_1990.rs` (host `cargo test`) pins the accepted
and rejected argument types, and `zap ir` over the whole golden corpus confirms
no well-typed `http` call regressed. Nominal-handle behaviour will be pinned by
its own tests when that slice lands.
