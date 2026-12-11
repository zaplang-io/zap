---
title: tls server context, client-certificate verification and SNI selection
status: Locked
issue: 2024
pr:
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# tls server context, mTLS and SNI selection

**Status:** Locked

# Context

`tls.listen(host, port, cert_path, key_path)` was the whole server configuration
(zaplang-io/zap#2024): contexts were client-only, so a server could not request
or verify client certificates (only the internal `_test_mtls_server` did), carried
one certificate per listener with no SNI selection, and had no server-side ALPN.

## Decision

- A context carries a **role** chosen at construction:
  `tls.create_default_context(tls.PURPOSE_CLIENT_AUTH)` (or
  `tls.SSLContext(tls.PURPOSE_CLIENT_AUTH)`) builds a **server** context;
  `PURPOSE_SERVER_AUTH` (the default) a client context. A server context uses
  `TLS_server_method`. The role is stored on the context config (ex_data on the
  `SSL_CTX`) and **enforced at the runtime**: passing a server context to
  `tls.connect`, or a client context to `tls.listen`, raises `ValueError`.
- `tls.listen(host, port, ctx)` — a 3-argument overload taking a prebuilt server
  context (its cert/key, verify mode, SNI table and ALPN). The 4-argument
  `tls.listen(host, port, cert_path, key_path)` form is kept. The overload is
  positional (its 3rd argument's type decides the form); the listener takes its
  own ref on the server `SSL_CTX`.
- **Client-certificate verification (mTLS):** `tls.set_verify_mode(ctx,
  tls.CERT_REQUIRED)` on a server context requests and requires a client
  certificate; `tls.load_verify_locations(ctx, client_ca)` supplies the CA. The
  handshake (and so the verification result) is observed lazily on the accepted
  connection's first I/O (#2010), as a `tls.SSLCertVerificationError`.
- **SNI selection** is a per-name certificate **table**: `tls.set_sni_cert(ctx,
  servername, certfile, keyfile="")` registers a child server context per name; a
  servername callback switches the connection to the matching child's certificate
  (a user callback was judged too much for the first cut — the issue allows a
  table). An unknown name keeps the listener's default certificate.
- **Server ALPN:** `tls.set_alpn_protocols` on a server context installs an ALPN
  select callback that picks the first server-preferred protocol the client also
  offered; no overlap fails the handshake.

## Consequences

- Mutual-TLS servers, SNI multi-certificate servers and ALPN-negotiated servers
  are now first-class, not confined to the internal test scaffold.
- SNI selection swaps the certificate only; per-name independent verify policy is
  out of scope for v1 (recorded in `PYTHON_DIFFERENCES.md`).
