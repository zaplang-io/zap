---
title: net.listen / net.connect options — backlog, reuse_port, dualstack, source address
status: Locked
issue: 1988
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# `net.listen` / `net.connect` creation-time options

**Status:** Locked

## Decision

`net.listen` combines socket+bind+listen and `net.connect` combines
socket+connect, so there was no point at which an option could be applied before
`bind`/`connect` (the gap #1988 reports). Rather than splitting them into a
Python-style two-step `socket()` / `setsockopt` / `bind` / `listen`, the
creation-time options are added as optional-trailing **keyword arguments with
defaults**, matching CPython's `socket.create_server` / `create_connection`
convenience constructors and the rest of `net`'s explicit-name style:

- `net.listen(host, port, backlog=128, reuse_port=False, dualstack=False)`
  - `backlog` — the `listen()` queue depth (was fixed at `128`).
  - `reuse_port` — sets `SO_REUSEPORT` before `bind`, so several listeners can
    share one port and the kernel load-balances accepts across them (raises where
    the platform lacks `SO_REUSEPORT`).
  - `dualstack` — turns `IPV6_V6ONLY` **off** on an IPv6 listener so it accepts
    both IPv6 and IPv4-mapped clients on one socket. It requires the bound socket
    to be IPv6 (a `ValueError`/OSError-style raise otherwise, mirroring
    `create_server(dualstack_ipv6=True)`, which demands `family=AF_INET6`); left
    at the OS default when `False`.

- `net.connect(host, port, timeout_ms=0, source_host="", source_port=0)`
  - `timeout_ms` — the #1984 relative dial timeout (unchanged).
  - `source_host` / `source_port` — bind a local source address before
    connecting (CPython `create_connection(source_address=(host, port))`).
    `source_host == ""` lets the OS choose the source (the pre-#1988 behaviour);
    `source_port == 0` is an ephemeral local port. The bind reuses the existing
    `zap_net_connect_bind_impl` source-address path (the #2378 `http.Client`
    `source_address` capability), which resolves the numeric source for each
    candidate target address's family.

The internal 2-argument `zap_net_listen` / `zap_net_connect` entry points are
unchanged (the `tls` listeners and the TLS dial route through them byte-for-byte);
the options are new `zap_net_listen_opts` / `zap_net_connect_opts` runtime
entries the facet lowers to, synthesizing the defaults for omitted trailing
arguments.

## Rationale

- **Keyword options, not a two-step `socket()`/`setsockopt()` dance.** The combined
  constructors are the common case and match `create_server` /
  `create_connection`; keyword defaults keep every existing `net.listen(host,
  port)` / `net.connect(host, port)` call unchanged and add the options without a
  new object model or a raw-constant surface.
- **`source_host=` / `source_port=` scalars, NOT a `source=(host, port)` tuple.**
  The issue sketched `source=("10.0.0.2", 0)`, but the seam keyword-default
  mechanism carries only scalar defaults (`Int` / `Bool` / `Str`); a tuple
  default is not expressible, and Zap has no union type to make the whole argument
  optional-or-tuple. Two scalar keywords with `""` / `0` defaults are the closest
  faithful spelling, are individually type-checked, and read as clearly as the
  Python tuple. (Flagged to the maintainer as a divergence from the issue's
  sketch.)
- **`dualstack` requires an IPv6 socket.** `IPV6_V6ONLY` only exists on an IPv6
  socket, so a dual-stack request on an address that resolves only to IPv4 is a
  caller error, exactly as `create_server(dualstack_ipv6=True)` rejects a
  non-`AF_INET6` family — surfaced as a raise rather than silently ignored.
- **`reuse_port` raises where unsupported**, like the existing
  `net.set_reuseport` (#994): a portable "off by default, explicit opt-in, honest
  failure where absent" surface.

## Consequences

- Load-balanced multi-listener servers (`reuse_port`), tuned accept queues
  (`backlog`), one-socket dual-stack listeners (`dualstack`), and
  source-address-bound clients (`source_host` / `source_port`) are all
  expressible without leaving the combined constructors.
- A golden pins the deterministic behaviour (a second `reuse_port` listener binds
  the same port; a source-bound client's `getsockname` equals the server's
  `getpeername`); the `dualstack` v6 path is environment-dependent and left to the
  socket-option round-trips.
- `net` remains **Experimental** (STABILITY.md §4.4). Builds on
  [stdlib/994-socket-options.md](994-socket-options.md) and the #2378 source-
  address path.
