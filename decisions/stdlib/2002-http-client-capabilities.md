---
title: http client gains verbs, body-optional request, a context manager, per-request options and a shared TLS context; proxy/source-address/low-level API split out
status: Locked
issue: 2002
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http` client capabilities

**Status:** Locked

## Context

The `http` client (zaplang-io/zap#2002) lacked a TLS context (custom CA / client
cert / disabled verification), proxy support, per-request options on `http.Client`
(`c.get(url, timeout=5)` was `ZAP4023`), a body-optional `request`
(`http.request("DELETE", url)` was `ZAP4025`), the `put`/`patch`/`delete`/`head`
verbs, a `with http.Client() as c:` context manager (`ZAP6001`), a local source
address, and a connection-level API. CPython spreads these across
`http.client.HTTPSConnection(context=, timeout=, source_address=)`, `set_tunnel`,
`urllib.request` and `ProxyHandler`. Cookie jar + body helpers are already in
`zaplang-io/requests` (D-0231).

The `tls` module already exposes a reusable client context — `create_default_context()`
(system roots) / `SSLContext()` (empty trust store), `load_verify_locations`
(custom CA, additive) and `load_cert_chain` (client cert / mTLS) — and
`zap_tls_dial_raw_impl` already accepts an external `SSL_CTX` and a verify flag.

## Decision

**Core `http` (this PR):**

1. **Method verbs** `http.put` / `patch` / `delete` / `head` / `options`
   (top-level) and the same on `http.Client`. `put`/`patch` carry a body (like
   `post`); `delete`/`head`/`options` are bodiless (like `get`). The top-level
   verbs lower through the shared `request` runtime path with a constant method —
   no new runtime entry points.
2. **Body-optional `request`**: `http.request(method, url)` is legal (minimum
   arity 2). `body` carries an empty-string seam default; the all-positional
   2-argument form is completed in lowering.
3. **`Client` context manager**: `with http.Client() as c:` drains and frees the
   pool on scope exit (even on unwind) via `__enter__`/`__exit__` (D-0069), the
   `Writer`/`TempFile` pattern; `shutdown()` stays and is idempotent.
4. **Per-request options** on the `Client` verbs: `timeout` (ms) and
   `max_redirects`, sentinel-encoded (`< 0` = inherit the client policy). A
   per-request `max_redirects=0` disables redirect following for that one request
   — the per-request redirect policy — `> 0` follows with that cap. These select
   among the existing `zap_http_pool_do` parameters; no runtime change.
5. **TLS context shared with the `tls` module**, as a **`Client` property**:
   `http.Client(tls_context=ctx)` dials https over a `tls` client context (its
   trust roots — custom CA via `load_verify_locations`; its client cert via
   `load_cert_chain`; its verify mode), and `http.Client(verify=False)` disables
   peer verification (no context). The pool stores the context's `SSL_CTX` (one
   up-ref, released in `pool_close`) and the verify flag, threaded into the dial
   via the existing `zap_tls_dial_raw_impl(ext_ctx, verify)`. The **one-shot
   verbs intentionally take no context** — custom TLS is a connection/Client
   property, matching Python's `HTTPSConnection(context=...)`.

**Stays in `requests`, not `http`** (confirming D-0231): the cookie jar and the
body helpers (form/multipart/JSON encoders).

**Deferred to a focused follow-up** (filed under epic #1972), not worked around:

- **HTTP proxy / CONNECT tunnel / `HTTP_PROXY`·`HTTPS_PROXY`·`NO_PROXY` env.**
  High-value but a large, self-contained block of networking C (absolute-form
  request-URI for plaintext proxies, a CONNECT tunnel for https, env parsing and
  `NO_PROXY` matching) that warrants its own PR with its own exhaustive goldens
  rather than being bolted on blind in the same change (CI is the sole full gate
  this round — no local runtime — so the networking C is best isolated).
- **Local source address.** Needs a bind-before-connect capability on the `net`
  connect path; whether that is a core `net` addition is assessed in the
  follow-up and reported per the golden rule if so.
- **Low-level connection-level API** (`HTTPConnection` putrequest/send/getresponse).
  Decided **out of core `http`** for now: the `Client` + verbs cover the
  high-level need, and the low-level incremental API is coupled to the streaming
  reader of #2001 (which depends on a core `io` backend — see
  `2001-http-bytes-and-streaming.md`). Revisit with that slice or in `requests`.
