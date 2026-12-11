---
title: tls client session resumption (per-context SSL_SESSION cache)
status: Locked
issue: 2406
pr:
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# tls client session resumption

**Status:** Locked

## Context

PR2 of epic #2031 (#2020) deferred session resumption to keep the configuration
PR focused, filing it as sub-issue zaplang-io/zap#2406. A client that reconnects
to the same server repeatedly pays a full handshake each time; TLS session
resumption lets the second and later handshakes be abbreviated. The maintainer
chose (in-session 2026-12-11) to fold #2406 into PR3 alongside the
`tls.session_reused` inspection call it pairs with.

## Decision

- `tls.set_session_reuse(ctx, on)` — enable/disable per-context client session
  resumption. On: switch the SSL_CTX client session cache on
  (`SSL_SESS_CACHE_CLIENT`) and install a `new_session_cb` that captures the
  session into the context's config blob. Off: switch it off, drop the callback,
  and free any cached session.
- A later `tls.connect(ctx)` offers the cached session (`SSL_set_session`) for an
  abbreviated handshake; observe the outcome with `tls.session_reused(conn)`.

### Capture via the new-session callback, not get1_session

The session is captured by OpenSSL's `new_session_cb`, not by
`SSL_get1_session` after the handshake, so **TLS 1.3** works: its session ticket
arrives in a post-handshake message (during the first read), which
`get1_session`-at-handshake would miss. The callback fires for both TLS 1.2 (at
the handshake) and TLS 1.3 (on first read).

### Per-context, not keyed by host (v1)

The cache holds the most recent session dialed through the context, not a
per-host table. A context is normally used for one server, so this is sufficient;
a per-host cache can follow if needed.

### Lifetime / concurrency

The cached `SSL_SESSION*` lives in the context config blob (ex_data on the
SSL_CTX, freed with the context's last ref). Save (callback, on a read thread) and
reuse (`SSL_set_session`, on a dial) can run on different OS threads for one
context, so a single process-wide mutex guards the slot; `SSL_set_session`
up-refs, so a concurrent replacement cannot free a session out from under an
in-flight handshake. This is the expected bug surface on the gc-boehm / arm64
merge-queue legs.

### Scope

Resumption applies to `tls.connect(ctx)`. It is not wired into `tls.wrap_socket`
or `tls.wrap_bio` in v1 (recorded in `PYTHON_DIFFERENCES.md`).

## Consequences

- Reconnects to the same server through one context can resume, cutting handshake
  cost. Closes the last open sub-issue of epic #2031.
