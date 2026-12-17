---
title: sort / sorted / min / max check element orderability in sema
status: Accepted
issue: 2490
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# `sort` / `sorted` / `min` / `max` check element orderability in sema

**Status:** Accepted.

## Decision

Without a `key=` (or with `key=None`), `list.sort()`, `sorted()`, `min()` and
`max()` require an orderable element, checked in sema with a located
`ZAP4024` at the call. Orderable means: an integer, a float, `bool`, `char`,
`str` or `bytes`; a tier-1 enum (by its tag); a tuple whose fields are all
orderable (compared field by field); or a type with a same-type `__cmp__`
(`@derive(Ord)` or hand-written, D-0047). A list, set, dict, `Optional`, sum
enum, complex number or interface value is not orderable. An erased element
stays permissive. The same rule applies to the result of a `key=` function.

## Rationale

`sorted()` / `.sort()` used to pass sema and fail in lowering with an
unlocated `ZAP6001`, while `min` / `max` had their own narrower rule. One rule,
matching what the lowering's sort plan and `emit_order_lt` implement, gives
the same located answer for all four. Python raises `TypeError` at run time
for these elements; a type-first language reports it at compile time.

## Consequences

- `min` / `max` now also accept `bytes`, tuples and tier-1 enum elements,
  which their lowering already supported.
- Ordering `Optional` or collection elements stays a `key=` projection away.
