---
title: http proxy / CONNECT tunnel / proxy env, source address, low-level API
status: Locked
issue: 2367
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http` proxy / CONNECT / source address (#2367)

**Status:** Locked

Follows #2002 (decisions/stdlib/2002-http-client-capabilities.md), which deferred
the connection/proxy surface.

## Decision (delivered here)

**Environment proxy, transparent to every client path.** The client honours
`HTTP_PROXY` / `HTTPS_PROXY` (and the lowercase curl spellings `http_proxy` /
`https_proxy`) with a `NO_PROXY` / `no_proxy` exclusion list, matching CPython's
`urllib.request.ProxyHandler` / `getproxies`:

- Resolution lives in the single dial choke point `zap_http_dial`, so it applies
  uniformly to `http.get` / `post` / `request`, the keep-alive `http.Client`
  pool, `http.stream`, and `http.request_from`. **It is gated on an env var being
  set** — with none set, the dial and request-building paths are byte-for-byte
  the pre-#2367 ones, so no existing behaviour or golden changes.
- A **plaintext** target is reached by dialing the proxy and sending an
  **absolute-form** request-target (`GET http://host[:port]/path HTTP/1.1`) with
  the origin `Host` header, per RFC 9112 §3.2.2.
- An **https** target is reached by opening a **CONNECT tunnel** through the
  proxy (`CONNECT host:port`, requiring a 2xx) and then running the normal
  verifying TLS handshake over the tunnelled socket (SNI + hostname
  verification against the real target).
- `NO_PROXY` entries match a host exactly or as a parent domain (`.example.com`
  or `example.com` both match `www.example.com`); `*` disables proxying
  entirely. The matcher and the proxy-value parser are verified by a standalone
  ASan/UBSan unit test (sub-domain, evil-suffix, IPv6 literal, userinfo, port
  overflow, empty-host cases).

The NO_PROXY matcher, proxy-value parser, CONNECT handshake and
TLS-handshake-over-an-existing-fd helper (`zap_tls_handshake_over_fd`, the second
half of `zap_tls_dial_raw_impl` factored for a pre-connected socket) are a
self-contained block, isolated behind the env gate.

## Deferred to the #2365 rebase slice (not in the first commit)

These are coupled to `http.Client`, whose shape is being finalized by PR #2365
(#2001/#2002) still in the merge queue; doing them against the merged `HttpClient`
avoids a three-way prelude conflict:

- **`http.Client(source_address=...)`** — bind-before-connect. Needs a
  bind-address capability on the core `net` connect path (a new internal connect
  variant that `bind()`s the local address before `connect()`), threaded through
  `zap_http_dial`. The dial already takes a direct/proxy decision at one point;
  the source address is an additive parameter defaulting to "none" (no behaviour
  change). Landed with the `Client` surface at rebase.
- **`set_tunnel` / explicit `Client` proxy config** — per-client proxy override
  (CPython `HTTPConnection.set_tunnel`), beside the env default.
- **Low-level `HTTPConnection` (`putrequest`/`send`/`getresponse`)** — the ADR
  for #2002 already decided this out of core `http`; it did not fall out cleanly
  from the streaming work, so it stays deferred (revisit in `zaplang-io/requests`
  or a later slice), as #2367 permits.

## Verification

Plaintext proxy (absolute-form) and `NO_PROXY` bypass are goldened end-to-end
with an in-process proxy/server (`http_proxy_absolute`, `http_proxy_no_proxy`).
The https CONNECT tunnel shares the goldened plaintext CONNECT path plus the
already-exercised verifying TLS handshake; its end-to-end TLS golden lands with
the #2365 `verify=False` client (the one-shot https client always verifies, so a
self-signed loopback tunnel cannot be goldened before that).
