---
title: net descriptors — socketpair / fileno / adopt-from-fd / SCM_RIGHTS fd passing (POSIX)
status: Locked
issue: 1996
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# `net` descriptor surface

**Status:** Locked

## Context

CPython's `socket` exposes `socketpair`, `sock.fileno`,
`socket.socket(fileno=fd)` / `fromfd`, `send_fds` / `recv_fds`. Zap `net` had
none, so a program could not make a connected pair for tests, read a socket's raw
fd, adopt an inherited descriptor (systemd socket activation / zero-downtime
restart), or pass a descriptor to another process (zaplang-io/zap#1996).

## Decision

New `net` functions (POSIX only — AF_UNIX + `SCM_RIGHTS`; the Winsock build raises
`OSError "not supported on this platform"`, matching the existing option-gate
style and the #993 Unix-domain precedent):

- `net.socketpair() -> (net.Socket, net.Socket)` — a connected `AF_UNIX`
  `SOCK_STREAM` pair. **Divergence:** no `family` / `type` / `proto` arguments
  (the no-constants style of the rest of `net`); it is always an AF_UNIX stream
  pair, which is what `socketpair` is used for.
- `net.fileno(sock) -> int64` — the raw fd, or `-1` on a closed/detached handle
  (CPython parity). Read-only: it never detaches, so the socket still owns and
  will close the fd. Plaintext only.
- `net.socket_from_fd(fd) -> net.Socket` / `net.listener_from_fd(fd) ->
  net.Listener` — adopt an inherited descriptor. **Divergence:** these TAKE
  OWNERSHIP of the fd (no `dup`), matching CPython's `socket.socket(fileno=fd)`,
  NOT `socket.fromfd` which dups; the returned handle's `close_conn` / GC
  finalizer closes the fd. Two named entry points stand in for CPython's single
  `socket(fileno=, type=)` because `net` has no socket-type constants.
- `net.send_fds(sock, data, fds) -> int64` — send `data` plus a `list[int]` of
  descriptors over an AF_UNIX socket (one `sendmsg` + `SCM_RIGHTS`; returns the
  data bytes sent). **Divergence:** a single `data` buffer (`str`/`bytes`), not an
  iterable of buffers. Requires ≥1 data byte and ≥1 fd (SCM_RIGHTS cannot travel
  on an empty datagram) — both are `ValueError`.
- `net.recv_fds(sock, bufsize, maxfds) -> (data, fds)` — receive up to `bufsize`
  data bytes and up to `maxfds` descriptors (`recvmsg` + `SCM_RIGHTS`). Returns
  the data as `str` and the fds as an **ordered** `list[int64]`. **Divergence:**
  a `(data, fds)` 2-tuple; CPython also returns `msg_flags` and the sender
  address, which Zap drops.

## Notes

The two sockets from `socketpair`, and an adopted fd, flow through `zap_sock_wrap`,
so they get the #2397 GC finalizer like any other socket. These are typed handles
(`net.Socket` / `net.Listener`, #1977); because a `net.Socket` type is unspellable
as a parameter annotation, the POSIX-only descriptor surface is covered by the
exhaustive sema tests rather than golden programs (there is no OS-skip sidecar for
the shared golden matrix, and AF_UNIX features have no goldens by that same
convention).
