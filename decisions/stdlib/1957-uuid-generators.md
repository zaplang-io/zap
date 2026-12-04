---
title: Uuid generators uuid1/uuid6/uuid7/uuid8 and getnode
status: Accepted
issue: 1957
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `Uuid` generators `uuid1`/`uuid6`/`uuid7`/`uuid8` and `getnode`

**Status:** Accepted

## Decision

The `uuid` module provides the full CPython generator surface plus the RFC 9562
additions:

- `uuid.uuid1(node=None, clock_seq=None)` — gregorian-time + node, CPython
  signature. Both arguments optional (interior-optional via
  `SeamDefault::Omitted`); omitted `node` uses `getnode()`, omitted `clock_seq`
  is randomized. Monotonic within the process (a last-timestamp guard bumps on
  collision).
- `uuid.uuid6(node=None, clock_seq=None)` — the field-reordered, time-sortable
  v1 (RFC 9562), same signature and monotonicity guard.
- `uuid.uuid7()` — unix-ms timestamp + a 42-bit monotonic counter (rand_a plus
  the top bits of rand_b), so values generated within one millisecond stay
  strictly increasing and the counter freezes rather than going backwards if the
  clock steps back. Time-ordered for database keys.
- `uuid.uuid8(a=None, b=None, c=None)` — RFC 9562 custom UUID; the three
  arguments fill the 48-bit, 12-bit and 62-bit free spans (masked to width),
  with the version/variant bits stamped. All optional.
- `uuid.getnode()` — returns an `int64` 48-bit node id. A process-stable random
  node with the multicast bit set (`| 0x010000000000`); **no hardware MAC is
  read**, so it leaks no machine identity, and it is cached for the process.

`uuid1`/`uuid6` lower to a C entry taking `(int64 node, int64 clock_seq)` where
`-1` encodes "omitted"; process-global state (`node`, per-version last
timestamp, v7 last-ms + counter) is guarded by a single
`PTHREAD_MUTEX_INITIALIZER` mutex.

## Rationale

`uuid1`/`uuid4` alone are not enough for modern use: `uuid6`/`uuid7`/`uuid8`
(RFC 9562) are the time-sortable/custom forms CPython 3.14 adds and that
database-key workloads want. `getnode()` is part of the CPython surface, but
reading a real MAC is a privacy and portability hazard, so a stable random
multicast node matches CPython's own fallback behaviour without ever exposing
hardware identity. Monotonic counters make `uuid7` safe as a primary key even
under high generation rates and backward clock steps.

## Consequences

- All generators build the `Uuid` value directly in the runtime (bypassing the
  `@validate` user-construction path), so the hot path has no validation cost
  while remaining 16 bytes by construction.
- `uuid1`/`uuid6`/`uuid8` optional-argument holes are recorded in
  `seam_sigs.rs` (`SEAM_METHOD_DEFAULTS` `Omitted`) with matching
  `seam_kwargs.rs` cases.
- `getnode()` returning a random (not hardware) node is a deliberate,
  documented divergence from reading the MAC; it matches CPython's documented
  fallback and is stable within a process run.
