---
title: net resolver & host helpers — gethostname, getfqdn, getaddrinfo, getnameinfo, getservby*, scope ids
status: Locked
issue: 1995
pr:
date: 2026-12-10
domain: stdlib
supersedes: 992-dns-resolution.md (the deferral of service-name resolution, partially)
superseded-by:
---

# `net` resolver & host helpers

**Status:** Locked

## Decision

Add the host-name and structured-resolution surface #992 left out, and fix the
IPv6 scope-id loss #1995 reports:

- `net.gethostname() -> str` / `net.getfqdn() -> str` — this machine's host name,
  and the fully-qualified name (the canonical name from resolving `gethostname()`,
  falling back to the bare name — CPython `socket.getfqdn` behaviour).
- `net.getaddrinfo(host, port) -> list[(family, host, port)]` — structured
  resolution WITH ports. An **ordered** `list` of 3-tuples (dict/set order is
  unspecified and seed-dependent in Zap, so an order-preserving list is the only
  faithful shape), `family` as the string `"ipv4"` / `"ipv6"` (the #992
  no-`AF_*`-constants style), `port` as an `int64`. `ai_socktype = SOCK_STREAM`,
  so each address appears once (as in `lookup_host`).
- `net.getnameinfo(ip, port) -> (host, service)` — the reverse of `getaddrinfo`.
- `net.getservbyname(name) -> int64` / `net.getservbyport(port) -> str` — the
  `/etc/services` name↔port map.
- **Scope ids are preserved.** `lookup_host` / `lookup_ipv6`, `getaddrinfo`,
  `recvfrom`, and `getpeername` / `getsockname` now format IPv6 addresses through
  `getnameinfo(NI_NUMERICHOST)`, which appends the `%zone` suffix a link-local
  address carries (`fe80::1%en0`) — the zone the bare `inet_ntop` dropped. An
  unscoped address formats identically to before. Inbound scope parsing is already
  free: `getaddrinfo` accepts `fe80::1%en0` as a node, so `net.connect` /
  `net.sendto` to a scoped address already worked.

`getaddrinfo`/`getnameinfo` run on the resolver bracketed by
`enter/leave_blocking` (as #992); numeric inputs resolve with no network. A
resolver failure raises `OSError`; a non-numeric `getnameinfo` IP is a
`ValueError`; an unknown service name/port is `OSError`.

## Rationale

- **`getaddrinfo` returns `(family, host, port)` 3-tuples, not CPython's
  `(family, type, proto, canonname, sockaddr)` 5-tuples.** `type` / `proto` are
  the `AF_*` / `SOCK_*` / `IPPROTO_*` constants Zap deliberately does not expose,
  and `canonname` is served by `getfqdn`; the `(family, host, port)` the issue
  sketches is what a caller feeds back into `net.connect(host, port)`. `family` is
  a string for the same reason as #992/#1261 (no `AF_*` constants). The list is
  built in the lowerer from a runtime handle (the `http.req_headers` count+getters
  pattern), so no runtime tuple-layout machinery is needed.
- **Service-name resolution is revisited, not kept deferred.** #992 deferred
  `getservbyname`-style resolution as low value. #1995 asks for it explicitly;
  `getservbyname` / `getservbyport` are thin `/etc/services` lookups with no
  network and clear value for protocol tools, so this ADR supersedes that one
  narrow part of #992. (Flagged to the maintainer as a parity decision.) The
  optional `proto` argument CPython's `getservbyname(name, proto)` takes is
  deferred — the common call is protocol-agnostic; a `proto=` keyword can be added
  later without breaking the signature.
- **Scope ids via `getnameinfo(NI_NUMERICHOST)`, not a hand-written `%zone`
  append.** `getnameinfo` is the portable, canonical way to render a scoped
  address and gives byte-identical output to `inet_ntop` for unscoped ones, so the
  change is invisible except where a zone was previously lost.

## Consequences

- A program can name itself (`gethostname` / `getfqdn`), resolve with ports
  (`getaddrinfo`), reverse-resolve (`getnameinfo`), map service names
  (`getservby*`), and round-trip a link-local IPv6 address without losing its
  zone.
- Goldens pin the deterministic cases (host name non-empty; numeric `getaddrinfo`
  yielding one `("ipv4", "127.0.0.1", 80)` tuple); service-name and reverse
  lookups depend on `/etc/services` and DNS and are pinned only by the host-only
  sema tests, and a scoped round-trip is left to platforms with a usable
  link-local interface.
- `net` remains **Experimental** (STABILITY.md §4.4). Builds on
  [stdlib/992-dns-resolution.md](992-dns-resolution.md).
