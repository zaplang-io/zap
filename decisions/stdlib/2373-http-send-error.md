---
title: http.send_error — standard error-reply helper
status: Locked
issue: 2373
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http.send_error` (#2373)

**Status:** Locked

Accepted into core `http` by decisions/stdlib/2003-http-server-abstraction.md: a
thin, universally useful error-reply helper so a bare `net` accept loop can
answer an error without pulling in a web framework (CPython
`BaseHTTPRequestHandler.send_error`, minus the handler/logging coupling).

## Decision

`http.send_error(conn, status)` and `http.send_error(conn, status, message)`
write a correctly framed error response over `conn` (plaintext or TLS). It
composes over the `zap_http_respond_core` path landed in #1998, so it inherits
that path's invariants: the IANA reason phrase (`zap_http_reason`, #1997), the
automatic `Date`, the computed `Content-Length`, the default `Content-Type:
text/plain; charset=utf-8`, and `Connection: close` (an error reply always
closes — no caller `Connection` header is passed). A bodiless status
(1xx/204/304) carries no body/length there, so `send_error` with such a status
sends a bodiless reply.

### Body shape: PLAIN TEXT

The default body is plain text, **not HTML** — lighter, and with no markup an
error body echoing a caller `message` has no injection surface:

```
send_error(c, 404)               ->  body "404 Not Found\n"
send_error(c, 404, "no such id") ->  body "404 Not Found: no such id\n"
```

CPython emits an HTML document; we deviate deliberately (recorded here). The
`message` is length-framed in the body, so a CR/LF in it cannot inject a header
or split the response (unlike a header value); it is passed through verbatim with
no validation. An unregistered status drops the empty reason phrase, so the body
is just `"<status>\n"` (or `"<status>: <message>\n"`).

The 2-argument form supplies an empty message in lowering (the body-optional
`request` pattern), so the backing runtime `zap_http_send_error(conn, status,
message)` always takes three arguments.

## Acceptance

Exact-wire-byte goldens (Date normalized), the sema argument-type row
(`[Handle, Int, Str]`, min 2 max 3), and the `seam_sigs` entry.
