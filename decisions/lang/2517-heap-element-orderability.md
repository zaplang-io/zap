---
title: A heap element must satisfy the sort orderability rule
status: Accepted
issue: 2517
pr:
date: 2026-12-17
domain: lang
supersedes:
superseded-by:
---

# A heap element must satisfy the sort orderability rule

**Status:** Accepted.

## Decision

`heap[T]` uses the orderability rule of `sorted()` / `min()` / `max()`
(#2490): numbers, `bool`, `char`, `str`, `bytes`, tier-1 enums, tuples of
those, and structs with `@derive(Ord)` or `__cmp__`. Any other element is a
located `ZAP4024` at the annotation or constructor. `float32` keeps its
`ZAP4027` and an unsigned element its own `ZAP4024` (#2518).

## Rationale

One ordering rule for every ordered operation. Python's `heapq` also orders
lists, but Zap does not order lists in `sorted()` either (#2490); a `list`
element is reported where it is written instead of as an unlocated lowering
error.
