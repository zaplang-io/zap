---
title: safe net socket GC finalizer via fd-ownership detach
status: Locked
issue: 2397
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# Safe socket GC finalizer (fd-ownership detach)

**Status:** Locked

# Context

#1989 added deterministic close (`with` / `close_conn` / `shutdown`) but a socket
dropped without an explicit close leaked its fd for the life of the process. The
intended fix — a GC finalizer that closes the fd at collection time — was added
and then **removed** when it broke the full/arm64/windows merge-queue legs
(zaplang-io/zap#2396): the `http` client and the `tls` paths pull a socket's
`fd` + netpoller `pd` out of the `ZapSock` and operate on those **directly across
their I/O parks, letting the GC handle go unrooted**. A naive finalizer closed the
**live** fd when the collector reclaimed that unrooted handle mid-exchange
(`http: remote closed before sending a response`, `tls: accept on a closed
listener`).

## Decision

Make the finalizer safe by modelling **fd ownership transfer** explicitly:

- Every `ZapSock` gets a finalizer (`zap_net_sock_finalize`) registered at its
  creation sites (`zap_sock_wrap` + the two manual constructors). It closes `fd`
  + `pd` **only when the handle still owns the fd** (`ZAP_FD_VALID(fd)`), then
  invalidates it — idempotent with `close_conn`, no allocation / park at GC time.
- Every site where `http` / `tls` take over a socket's `fd` + `pd` **detaches**
  the originating `ZapSock` via `zap_sock_detach` (sets `fd = -1`, `pd = NULL`), so
  the finalizer (and a stray `close_conn`) skips it and the new raw-fd owner is
  solely responsible for the close. The five transfer sites are all in
  `crypto_jose.inc.c`: the TLS client dial, the TLS listener wrap, the proxy
  CONNECT tunnel, and the two `http` direct-dial paths.

`net.reader` keeps its `ZapSock` **traced** (the socket outlives the reader and is
never detached — the reader does not own the fd), so it is unaffected.

## Why this is safe where the naive finalizer was not

The bug was an unrooted handle whose fd had been *handed off*. Detaching at the
hand-off point means the collected handle no longer claims the fd, so the
finalizer is a no-op for it and the real owner closes exactly once. `-1` assigned
to a Windows `SOCKET` is `INVALID_SOCKET`, so `ZAP_FD_VALID` reads false after a
detach on every platform.

## Tests

A pure-`net` GC-pressure golden (`net_sock_finalizer.zap`) drops unclosed sockets
in a loop with `gc.collect()` and proves a concurrently-live connection is
unharmed. The `http` / `tls` detach paths are guarded by the existing
`http.zap` / `tls.zap` goldens — the exact fixtures that failed in #2396 with the
naive finalizer — which now run with the finalizer globally active.
