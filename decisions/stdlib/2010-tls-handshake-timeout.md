---
title: tls.accept runs the server handshake lazily; connect/accept gain timeouts
status: Locked
issue: 2010
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# Lazy server handshake and TLS handshake timeouts

**Status:** Locked

## Context

`tls.accept` ran the server-side handshake inline, one peer at a time, with every
park unbounded (zaplang-io/zap#2010): one client that connects and sends nothing
stalled the whole accept loop — a denial of service. `tls.connect` had no
timeout, so a server that accepts TCP and never replies hung the caller. A failed
handshake was discarded without a report, so a server could not observe rejected
clients.

## Decision

- **Lazy server handshake.** `tls.accept` now builds the server `SSL` in
  accept-state and returns the connection **immediately** after the TCP accept,
  without running the handshake. The handshake runs on the connection's first
  `send` / `recv` / reader (`zap_tls_require_handshake`, driving
  `SSL_do_handshake`), in the handler coroutine. So one stalled or silent peer
  can never block `tls.accept` or delay other peers — mirroring CPython's
  `do_handshake_on_connect=False`.
- **`tls.accept(listener, handshake_timeout=)`** (ms; 0 = a safe 30 s default)
  bounds the deferred handshake; it parks on WANT_* and raises on failure.
- **`tls.connect(host, port, ctx=, timeout=)`** (ms; 0 = none) bounds the TCP
  connect + handshake (a deadline threaded into the dial). `ctx` is an optional
  interior positional (its `SeamDefault::None` lets `connect(host, port,
  timeout=…)` bind with no context).
- **Observable failures.** Because the handshake now runs in the handler, a
  failed or rejected handshake (including a client-certificate verification
  failure) raises `tls.SSLError` / `tls.SSLCertVerificationError` to the handler's
  first I/O, and a timeout raises `TimeoutError` — rather than being silently
  skipped.

### Behaviour change (recorded)

`tls.accept` no longer skips a bad peer inline and keep looping; it returns every
accepted socket, and the handshake result surfaces on the handler's first I/O.
D-0093's "one bad peer never kills the server" still holds (the failure is now a
per-connection handler exception, not an accept-loop failure), and it is more
CPython-faithful. Server code that spawns a handler per `accept` is unaffected;
code that assumed `accept` pre-completes the handshake should do its first I/O
inside the handler's error handling.

## Consequences

A single stalled client can no longer take the server down. Both sides have a
bounded, configurable handshake timeout. The user-facing keywords are `timeout`
and `handshake_timeout` (not the internal `*_ms`).
