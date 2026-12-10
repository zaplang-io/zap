---
title: net.shutdown (half-close); sockets usable with `with`; a GC finalizer closes leaked fds
status: Locked
issue: 1989
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# `net.shutdown`, `with`, and the socket finalizer

**Status:** Locked

## Context

There was no half-close (`close_conn` closes both directions), so request/reply
protocols that signal end-of-request by closing the write side could not be
written; sockets were not usable with `with`; and an unclosed handle (e.g. on an
exception path) kept its descriptor for the life of the process
(zaplang-io/zap#1989).

## Decision

- **`net.shutdown(sock, how)`**, `how` ∈ `"read" | "write" | "both"` (a string
  selector, the `"ipv4"`/`"ipv6"` style of `inet_pton`), lowering to
  `shutdown(fd, SHUT_RD/WR/RDWR)`. An unknown direction is a `ValueError`; a
  syscall failure is an `OSError`. **Plaintext only** — shutting down the raw fd
  of a TLS connection would desync the session (use `tls.close_conn`); a TLS
  handle is refused (the AnySock arg kind only admits `net` handles, and the
  runtime re-checks). TLS half-close is not exposed (follow-up if wanted).
- **`with net.connect(...) as c:`** — a socket handle is a context manager that
  binds the socket itself (`c`) and closes it on block exit, on **every** path
  (normal, exception unwind, structured early-exit). This needed no new core
  machinery: the socket close rides a `Cleanup::SocketClose` variant mirroring the
  existing `arena` / `pin` with-cleanups (`crates/ir/src/lower.rs`); sema binds a
  `NetHandle` manager to itself (mirroring the crypto hash-scope special case).
  Applies to listeners, connections and datagram sockets.
- **GC finalizer**: every socket handle registers `zap_gc_register_finalizer`, so
  a handle reclaimed without an explicit `close_conn` closes its fd + netpoller
  descriptor at collection time. Idempotent with explicit close (fd = -1 is
  skipped); runs with no allocation and no park; a handle reachable only by the
  collector has no parked waiter, so the close cannot race a live wait.
