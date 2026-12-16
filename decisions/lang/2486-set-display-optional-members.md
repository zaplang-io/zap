---
title: A set display in a set[Optional[T]] context lifts its members like a list display
status: Accepted
issue: 2486
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# A set display in a `set[Optional[T]]` context lifts its members

**Status:** Accepted.

## Decision

Where `set[Optional[T]]` is expected (a typed binding, a reassignment, an
argument, a return), a set display may mix `None` and bare `T` values:
`set[Optional[int64]] s = {None, 1}`. Each member is lowered against the
`Optional[T]` context: `None` is the tagged none and a bare `T` is wrapped in
`Some`, exactly like a list display element (#1265). A member that is not a
`T` is still `ZAP4001`.

A bare `T` probe of such a set is wrapped in `Some` too, so `1 in s`,
`1 not in s`, `s.discard(1)` and `s.remove(1)` find the stored `Some(1)`
(before, `in` failed in lowering and the methods rejected the argument).

## Rationale

`list[Optional[int64]] xs = [None, 1]` was accepted, the set display was not,
and `set[Optional[T]]()` plus `add` already worked (#704), so only the display
and the probes were missing. Python accepts `{None, 1}` as a
`set[int | None]`.

Sema's `coercible` gives a `set` member the same bare-payload `Optional` lift a
list element already has (the key positions otherwise stay exact). Lowering's
`lower_set_lit` lowers each member through `expr_collection_context` with the
`Optional[T]` element type, the same call the list display uses.

## Consequences

- Like the list rule, the lift is element-wise in `coercible`, so a
  `set[int64]` **variable** is also accepted where `set[Optional[int64]]` is
  expected and is reinterpreted rather than converted. That soundness gap
  already exists for lists and is tracked in #2493.
- `dict[Optional[K], V]` displays and bare-key probes have the same gap; tracked
  in #2496.
