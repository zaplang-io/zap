---
title: tls connections and listeners have a safe lifecycle (closed-guard, finalizer, with)
status: Locked
issue: 2012
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# Safe tls connection / listener lifecycle

**Status:** Locked

## Context

`tls.close_conn` set `ssl = NULL`, `fd = -1`, but `tls.send` / `tls.recv` did not
check, so `SSL_write(NULL, …)` / `SSL_read(NULL, …)` after a close segfaulted on
OpenSSL 1.1.1 / 3.0.x (zaplang-io/zap#2012). `tls.port` on a closed listener
returned 0 with no error. `ZapTls` / `ZapTlsListener` had no finalizer, so a
handle not explicitly closed (an exception path) leaked its descriptor and
OpenSSL state for the life of the process. There was no `with` support.

## Decision

- **Closed-handle guard.** `tls.send` / `tls.recv` raise `OSError(EBADF)` on a
  closed connection (CPython parity) instead of dereferencing a NULL `SSL *`;
  `tls.port` raises `OSError(EBADF)` on a closed listener (its lowering is now a
  throwing call).
- **GC finalizers.** `ZapTls` and `ZapTlsListener` register finalizers
  (`zap_tls_conn_finalize` / `zap_tls_listener_finalize`, modelled on net's
  `zap_net_sock_finalize`, #2397): a dropped handle still releases its fd +
  OpenSSL state. They are idempotent with the explicit close via the fd/ssl
  guards; the finalizer does **not** `SSL_shutdown` (no close_notify round trip —
  a finalizer must never park).
- **`with` support.** `tls.Conn` and `tls.Listener` are context managers (bind to
  self; closed on every exit path via a `TlsClose` cleanup that emits
  `zap_tls_close` / `zap_tls_close_listener`, chosen at compile time from the sema
  kind). A `tls.Context` is **not** a context manager (it owns no fd / session —
  mirrors Python, where `SSLContext` is not one); using it in `with` is a
  lowering-level "not a context manager" error.
- **Double close** is idempotent (the pre-existing fd/ssl guards).

### Full-duplex concurrency (recorded divergence)

OpenSSL does not allow concurrent calls on one `SSL` object. Using a single
`tls.Conn` from two coroutines at once (a reader and a writer on separate
workers, or a close racing an in-flight call) is **unsupported** — the behaviour
is undefined. v1 records this rule rather than adding a per-connection in-use
lock; a future change may make it raise. (The issue permits "make safe **or**
raise, and record the rule".)

## Consequences

Every operation on a closed connection or listener raises a catchable error on
every supported OpenSSL version; a leaked handle is reclaimed; `with
tls.connect(...) as c:` / `with tls.listen(...) as l:` close deterministically,
including on an exception.
