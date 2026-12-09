---
title: http TLS streaming golden (verify=False vs self-signed loopback)
status: Locked
issue: 2380
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# TLS streaming golden (#2380)

**Status:** Locked

Deferred from #2366. The streaming body reader/writer decoder was ASan-verified
and goldened over **plaintext** loopback; a streaming **https** golden was
deferred because it needs `http.Client(verify=False)` against a self-signed
loopback server, which landed in #2365 (the one-shot https client always
verifies).

## Decision

Add a golden exercising the streaming decoder over the TLS transport-fill seam
(`zap_http_tls_fill`) that the plaintext `http_stream_*` goldens exercise over
plain sockets: a self-signed loopback TLS server streams a chunked body (and a
Content-Length body); a `http.Client(verify=False)` streaming request
(`http.stream` through the Client's TLS-insecure pool) reads it incrementally via
`http.body_reader`, asserting the decoded body. No new runtime code — this closes
the last deferred item of the #2366 streaming slice by proving the existing
decoder over TLS.

## Acceptance

A TLS streaming golden (chunked + Content-Length) using `verify=False` against a
self-signed loopback server, mirroring the plaintext `http_stream_*` cases.
