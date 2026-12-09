---
title: http streaming / incremental server responses + keep-alive accept loop
status: Locked
issue: 2374
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http` streaming server responses + keep-alive (#2374)

**Status:** Locked

Deferred from #1998. PR C fixed server-response framing correctness (a caller can
hand-frame a chunked response; `Transfer-Encoding`/`Content-Length` can never
both appear) but left no *incremental* server write path and no persistent-
connection accept loop. This adds the core primitives; the larger lifecycle
(`serve_forever` / dispatch / shutdown / logging) stays in `zaplang-io/fastzap`
per D-0061 and decisions/stdlib/2003-http-server-abstraction.md.

## Decision

### Streaming writer spelling

```zap
auto w = http.begin_response(conn, 200, headers)   # writes the head
http.write_chunk(w, piece)                          # repeatable
http.end_response(w)                                # finishes the body
```

`http.begin_response(conn, status[, headers])` writes the status line + headers
once and returns an opaque writer handle (sema-typed `bytes`, like the other
handles); the body is never buffered whole. `headers` is optional and takes a
`dict[str, str]` **or** a `list[(str, str)]` of pairs (repeatable headers, the
`http.respond` shape). `http.write_chunk(w, piece)` streams a body piece;
`http.end_response(w)` finishes it.

### Framing (decided at begin_response from the headers)

- a caller `Transfer-Encoding: chunked`  -> chunked framing;
- a caller `Content-Length`               -> identity (the caller frames the
  length; `write_chunk` passes pieces through verbatim);
- neither                                 -> `Transfer-Encoding: chunked` is
  added and chunked framing used (the SSE / unknown-length default).

`begin_response` shares respond's header validation (#1973) and the auto `Date`
/ default `Content-Type` / default `Connection: close` rules, but writes no body
and no auto `Content-Length`. In chunked mode `write_chunk` emits
`<hex len>\r\n<bytes>\r\n` (an empty piece is a no-op — an empty chunk would be
the terminator); `end_response` writes the terminating `0\r\n\r\n`. In identity
mode pieces pass through and `end_response` is a no-op. `end_response` is
idempotent.

### Keep-alive accept loop

`http.keep_alive(req) -> bool` is the predicate that drives a reuse loop:
HTTP/1.1 keeps the connection alive unless `Connection: close`; HTTP/1.0 only
when `Connection: keep-alive`. A caller opts in at the wire level with
`Connection: keep-alive` on each response (via `http.respond`/`begin_response`)
and loops `read_request` / respond / `if not http.keep_alive(req): break`. The
non-pipelined sequential case (a client that waits for each response before
sending the next request) is what the core supports; request pipelining stays
out of scope.

### GC discipline

The writer's transport (fd/pd/ssl) lives in a malloc'd `ZapHttpRespWriter`; the
GC handle's atomic data holds only a raw (non-GC) pointer to it, read once per
call before any send park — the io-callback-reader discipline (#2366), so a
WANT_WRITE park never leaves a stale GC-interior pointer. The writer backend is
intentionally not freed on `end_response` (a tiny per-response leak, like the
pool struct), so a double `end` is a clean no-op rather than a use-after-free.

## Acceptance

Incremental chunked + Content-Length server writes with exact-wire-byte goldens
and ASan-verified framing; a keep-alive request loop goldened over loopback (two
requests on one connection).
