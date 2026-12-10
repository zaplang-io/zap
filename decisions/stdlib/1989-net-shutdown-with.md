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
- **GC finalizer (leak safety-net): DEFERRED.** The intent was to close the fd of
  a socket handle reclaimed without an explicit `close_conn`, so a dropped handle
  (e.g. on an exception path) does not leak its descriptor for the life of the
  process. A naive finalizer is **unsafe here**: the `http` client and the `tls`
  paths deliberately hold a socket's `fd` + netpoller descriptor directly and let
  the GC handle go unrooted across their I/O parks (see the `zap_sock_shutdown`
  comment), so a finalizer that closes on collection closes a **still-live** fd
  mid-exchange (observed as "remote closed before sending a response" / "accept on
  a closed listener" on the full/arm64/Windows legs). A correct version needs the
  fd-ownership transfer to **detach** the handle (set its fd to -1) wherever
  http/tls take over the fd. That is a cross-cutting change, so it is deferred to a
  linked sub-issue of #2000; `with` + `close_conn` already give deterministic
  close, which is the bulk of the value. No finalizer ships in this PR.
