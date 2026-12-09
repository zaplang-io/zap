---
title: http streaming response reader / request writer and incremental server body read
status: Locked
issue: 2366
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http` streaming surface (#2366)

**Status:** Locked

Follows #2001 (decisions/stdlib/2001-http-bytes-and-streaming.md), which added
the `bytes` body accessors and deferred streaming pending a non-fd `io` reader
backend. That backend now exists (decisions/runtime/2366-io-callback-reader.md);
this is the thin `http` composition over it.

## Decision

1. **Streaming response reader.** `http.stream(method, url, body[, headers][,
   timeout]) -> response` sends the request (`Connection: close` — the streaming
   client does not pool) and reads **only** the status line + headers, leaving
   the body on the wire. `http.status` / `http.header` / `http.headers` /
   `http.final_url` work exactly as on an eager response. `http.body_reader(resp)
   -> io reader` composes with `io.readn` / `io.readall` / `io.readline` /
   `io.lines`, decoding the body incrementally (`Content-Length`, chunked, or
   read-to-EOF) so a large download is never held whole in memory. On an *eager*
   response (`http.get` etc.) `http.body_reader` replays the already-read body
   through an in-memory backend, so the accessor always composes.

2. **Streaming request writer.** `http.request_from(method, url, body_reader[,
   headers][, timeout]) -> response` streams the request body as HTTP/1.1
   chunked transfer, pulling it from an `io` reader (e.g. `io.reader` over a
   file) via the alloc-free `zap_io_readn_into`, so a large upload is never held
   whole. Spelled as a distinct verb rather than `request(body_reader=...)`
   because the body parameter's type differs (a reader handle, not str/bytes);
   overloading `request`'s `body` would blur its type-check. (Open to renaming to
   a `request(body_reader=)` kwarg if the maintainer prefers.)

3. **Incremental server body read.** `http.read_request_stream(conn) -> request`
   parses the request line + headers exactly like `http.read_request` but defers
   the body; `http.req_body_reader(req) -> io reader` reads it incrementally
   (`Content-Length` or chunked). The server keeps the connection to write its
   response, so the reader borrows it and never closes it.

4. `http.close_reader(reader)` releases an abandoned stream backend (a partial
   read never driven to EOF). Reading to EOF frees it automatically.

The framing decoder is a single incremental state machine shared by client and
server (`ZapHttpStream` + `zap_http_stream_fill` in crypto_jose.inc.c), correct
under arbitrary TCP fragmentation (verified by a standalone ASan/UBSan harness
down to 1-byte fills, since loopback goldens deliver whole buffers).

## Scope / deferred

- **Redirects:** `http.stream` does not follow 3xx (a redirect response is
  returned as-is for the caller to inspect) — streaming + redirect-following is a
  follow-up.
- **TLS streaming golden:** deferred to the #2365 rebase. A streaming https
  client against a self-signed loopback server needs `http.Client(verify=False)`
  / a shared TLS context, which land in #2365; the one-shot https client always
  verifies. Plaintext streaming is goldened now; the TLS path shares the exact
  same decoder and transport-fill seam (`zap_http_tls_fill`) the one-shot client
  already exercises over TLS.
- Cookie jar / body helpers remain in `zaplang-io/requests` (D-0231).
