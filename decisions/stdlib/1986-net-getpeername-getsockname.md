---
title: net.getpeername / net.getsockname return (host, port)
status: Locked
issue: 1986
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# `net.getpeername` / `net.getsockname`

**Status:** Locked

## Context

`net.accept` returned only the connection handle and `net.port` only the local
port, so a server could not read a peer's address (logging, rate limiting, IP
allow-lists) nor the local IP of a socket (zaplang-io/zap#1986).

## Decision

- `net.getpeername(conn) -> (str host, int64 port)` — the remote address.
- `net.getsockname(sock) -> (str host, int64 port)` — the local address.
- A flat `(host, port)` tuple (the #991 flat-tuple convention), unpacked from a
  `ZapAddr` GC object via two getters, exactly like `net.recvfrom`.
- **Cross-transport**: valid on a plaintext TCP socket, a connected UDP socket
  AND a TLS connection — a read-only address query never touches the stream, so
  unlike `recv`/`send`/`close` it is not plaintext-only. The fd is read through
  `zap_conn_fd`, which dispatches on the shared `kind` tag.
- **AF_UNIX raises `ValueError`** (it has no host/port), mirroring `net.port`.
- **No IPv6 scope/zone id** in the host string — the address is formatted with
  `inet_ntop` (RFC 5952), matching the `net.inet_ntop` surface (#1261). Zone ids
  belong to the resolver work (#1995, PR C).
- An unconnected (`getpeername` ENOTCONN) or closed (EBADF) socket raises
  `OSError`.
- Positional single argument; `seam_sigs.rs` rows added (`sock`), no kwargs.
