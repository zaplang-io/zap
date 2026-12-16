---
title: dict[Optional[K], V] displays and bare-key probes
status: Accepted
issue: 2496
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# `dict[Optional[K], V]` displays and bare-key probes

**Status:** Accepted.

## Decision

The dict analogue of #2486 (`set[Optional[T]]`):

- A display against `dict[Optional[K], V]` admits `None` and bare `K` keys
  (`{None: 1, 2: 3}`); each key is lowered against the `Optional[K]` context,
  so `None` is the none key and a bare `K` is wrapped in `Some`.
- A bare `K` (or `None`) probes such a dict: `k in d`, `d[k]`, `d.get(k)`,
  `d.get(k, default)`, `del d[k]`; it is wrapped in `Some` before hashing.
- A bare `K` passed to a user or prelude dunder's `Optional[K]` parameter
  through an operator (`c[2]` on a `collections.Counter[Optional[int64]]`) is
  wrapped the same way.

An existing `dict[K, V]` is still not a `dict[Optional[K], V]` (#2493).

## Rationale

Python's `dict[int | None, int]` takes `{None: 1, 2: 3}` and `2 in d`; Zap's
set already did (#2486). The wrap is done at the shared probe-key chokepoint
(`coerce_probe_key`), so every probe gets it.

## Consequences

- `dict` has no `pop()` yet (#2505); it gets the same probe when added.
- `oset[Optional[T]]` is not covered: an `oset` of struct / `Optional`
  elements is not supported yet (#2506).
- A bare `None` index into a dunder's `Optional[K]` parameter (`m[None]`,
  `Counter` `c[None]`) is not lowered in context yet (#2507).
