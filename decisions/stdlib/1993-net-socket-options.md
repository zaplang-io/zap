---
title: net socket options — broadcast, linger, v6only, TTL, multicast interface + getters
status: Locked
issue: 1993
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# More `net` socket options

**Status:** Locked

## Decision

Extend the named `set_*` / `get_*` socket-option surface (#994,
decisions/stdlib/994-socket-options.md) with the options #1993 lists, in the same
explicit-name style (no generic `setsockopt(level, opt, value)`, no `SO_*` / level
constants):

- `net.set_broadcast(sock, on)` / `net.get_broadcast(sock) -> bool` —
  `SO_BROADCAST`; without it the kernel refuses a UDP broadcast send.
- `net.set_linger(sock, seconds)` / `net.get_linger(sock) -> int64` — `SO_LINGER`.
  `seconds < 0` turns lingering **off** (the getter reports `-1`); `seconds >= 0`
  turns it on with that timeout, and `0` makes `close` abortive (an RST, no
  `TIME_WAIT`). One signed integer encodes the on/off-plus-timeout pair, so no
  struct or tuple is exposed.
- `net.set_v6only(sock, on)` / `net.get_v6only(sock) -> bool` — `IPV6_V6ONLY`, the
  standalone dual-stack toggle (creation-time control is `net.listen(dualstack=)`,
  #1988).
- `net.set_ttl(sock, hops)` / `net.get_ttl(sock) -> int64` — the **unicast** TTL
  (`IP_TTL`) or hop limit (`IPV6_UNICAST_HOPS`), `0..255`, family-dispatched on the
  kernel's view of the socket (so it works on a TCP socket, whose cached family is
  `AF_UNSPEC`). The multicast counterpart stays `net.set_multicast_ttl`.
- `net.set_multicast_if(sock, iface)` and a new `iface=""` keyword on
  `net.join_multicast(sock, group, iface="")` — the outgoing / membership
  interface. IPv4 takes a numeric local interface address; IPv6 takes an interface
  **name** (resolved with `if_nametoindex`). `""` = the default interface.
- The getters #994 omitted: `net.get_reuseaddr`, `net.get_reuseport`,
  `net.get_multicast_ttl`, `net.get_multicast_loopback`.

A `setsockopt`/`getsockopt` failure (e.g. a v6-only option on a v4 socket) raises
a catchable error; an out-of-range TTL or a malformed interface/group is a
`ValueError`.

## Rationale

- **Named options, not a generic `setsockopt`.** Consistent with #994 and the rest
  of `net`: self-documenting, type-checked (`bool` vs byte count vs hop count), and
  portable (the runtime maps each to the right level/optname), with `SO_REUSEPORT`
  the only `#ifdef`-guarded knob.
- **`set_linger(seconds)` — one signed int, not a `(on, timeout)` tuple or a struct.**
  `-1` for off and `>= 0` for the timeout captures every useful state (including
  the abortive `0`) in a single scalar that round-trips through the getter, with no
  `struct linger` surface and no tuple (which the seam defaults cannot carry
  anyway).
- **`set_ttl` dispatches on the kernel's family, not the handle's cached one.** A
  TCP socket leaves the datagram-only `family` cache at `AF_UNSPEC`, so the TTL
  setters read the family via `getsockname`; this is the one option here that
  applies to stream sockets too.
- **`iface`, not `interface`.** `interface` is a reserved keyword in Zap (the
  operator-capability interfaces), so the keyword argument and the
  `set_multicast_if` parameter are spelled `iface`. IPv4 interface = a numeric
  address; IPv6 interface = a name (the kernel addresses v6 membership by index,
  which `if_nametoindex` resolves) — matching CPython's `IP_ADD_MEMBERSHIP` (v4
  address) vs `IPV6_JOIN_GROUP` (v6 index) argument shapes.

## Consequences

- LAN discovery (`set_broadcast`), bounded / abortive close (`set_linger`),
  standalone dual-stack control (`set_v6only`), scoped probes (`set_ttl`), and
  interface-selected multicast (`join_multicast(iface=)` / `set_multicast_if`) are
  now all expressible; every option #994 set has a matching getter.
- A golden pins the deterministic round-trips (boolean options read back exactly,
  TTL and linger return what was set, `-1` after linger-off); a real multicast
  join needs a route, so it stays guarded as in #1142.
- **Selecting an IPv6 multicast interface by name is POSIX-only.** The name→index
  resolution uses `if_nametoindex`, which on Windows lives in `iphlpapi` (a
  library the runtime does not link); the Windows build raises a clear "not
  supported on this platform" for that one path (IPv4 interface-by-address and the
  default interface still work everywhere), mirroring how `peer_cred` and the
  keepalive tuning degrade on platforms that lack their primitive.
- `net` remains **Experimental** (STABILITY.md §4.4). Builds on
  [stdlib/994-socket-options.md](994-socket-options.md) and the #1142 multicast
  options.
