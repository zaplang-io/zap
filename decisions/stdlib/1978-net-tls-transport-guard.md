---
title: net.* and tls.* I/O entry points guard the connection transport tag at runtime
status: Locked
issue: 1978
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# The net/tls transport guard

**Status:** Locked

## Context

`ZapTls` and `ZapSock` share the same leading `int kind` tag so `http` can accept
either transport through one handle. But `zap_net_send` / `zap_net_recv` /
`zap_net_close` / `zap_net_port` cast to `ZapSock` **without checking the tag**
(zaplang-io/zap#1978): `net.send` on a TLS handle wrote the payload *unencrypted*
on the TCP stream, `net.recv` returned raw TLS records, and `net.close_conn`
closed the fd without `SSL_shutdown`/`SSL_free` (leaking the session). The
reverse was also unguarded: `tls.send` / `tls.recv` / `tls.close_conn` cast a
plain `net` handle to `ZapTls` and read an `SSL *` from beyond the `ZapSock`
fields (out of bounds).

## Decision

- **`net.send` / `net.recv` / `net.port` / `net.close_conn` refuse a TLS handle**
  (`zap_net_require_plain`): if the tag is not `ZAP_CONN_PLAIN` they raise a
  catchable `ValueError` instead of touching the raw stream.
- **`tls.send` / `tls.recv` / `tls.close_conn` refuse a plaintext handle**
  (`zap_tls_require_tls`): the reverse guard.
- Socket options meaningful on a TLS connection (`set_nodelay`, `set_keepalive`,
  …) are **not** guarded and keep working on either transport.
- `net.close_conn` and `tls.close_conn` are now lowered as throwing calls
  (invoke), since the guard can raise.

The typed handles (#1977) already make the static misuse a compile error; this
runtime guard is defence-in-depth for the erased paths (`http` deliberately
accepts both transports through one dynamically-typed handle).
