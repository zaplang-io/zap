---
title: set has Python's mutation and set-algebra methods
status: Accepted
issue: 2480
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# `set` has Python's mutation and set-algebra methods

**Status:** Accepted.

## Decision

The built-in `set[T]` gains Python's `set` surface:

- `remove(x)` raises `KeyError(repr(x))` when `x` is absent. `discard(x)` does
  not raise. `pop()` returns an arbitrary member and raises
  `KeyError('pop from an empty set')` when the set is empty. `clear()` empties
  the set.
- `copy()`, and `union` / `intersection` / `difference` (any number of
  operands) and `symmetric_difference` (one operand) return a new `set[T]`.
- `update` / `intersection_update` / `difference_update` (any number of
  operands) and `symmetric_difference_update` (one operand) mutate the set in
  place.
- `issubset` / `issuperset` / `isdisjoint` return `bool`.
- An operand is any iterable whose elements fit `T`, as in Python.
- Every argument is positional-only, as in CPython. A keyword is ZAP4023. These
  are built-in collection methods, not seam functions, so they have no
  `seam_sigs.rs` rows (the D-0213 rule covers seam module functions).

The operator forms (`|`, `&`, `-`, `^`) are not part of this decision (#2487).

## Implementation

- Runtime: `zap_set_discard_*`, `zap_set_remove_*`, `zap_set_pop_*`,
  `zap_set_clear` and `zap_set_copy`. A deleted slot becomes a tombstone.
  Tombstones count against the load factor, so a probe always meets an empty
  slot, and the next rehash drops them (at the same capacity when the live
  count is low). `pop` resumes its scan at a finger.
- Lowering composes the algebra from those primitives plus `add` / `contains`,
  over a `zap_set_items` snapshot. Every intermediate set is an IR value, rooted
  on the shadow stack. No runtime routine holds a fresh GC object across a user
  `__hash__` / `__eq__` callback. Struct, tuple and exception members use the
  same key functions as `add` and `in`.
- `dict` had the same flaw: `del d[k]` tombstones were never counted, so
  rounds of insert/delete of distinct keys turned every empty slot into a
  tombstone, and the next probe for a missing key looped forever. The dict now
  counts tombstones against its load factor and rehashes in place, like the set.
- A self-aliased call is well-defined because it iterates a snapshot:
  `s.difference_update(s)` and `s.symmetric_difference_update(s)` empty `s`.

## Rationale

Only `add` and `reserve` existed, so common Python idioms (`s.discard(x)`,
`s.pop()`, `a.union(b)`) did not compile.
