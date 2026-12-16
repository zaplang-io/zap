---
title: sorted() and sum() accept any iterable
status: Accepted
issue: 2485
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# `sorted()` and `sum()` accept any iterable

**Status:** Accepted.

## Decision

`sorted(iterable, key=..., reverse=...)` accepts any iterable, as in Python: a
`set`, an `oset`, a `dict` (its keys), a variadic or fixed homogeneous tuple, a
`range`, a `str` (its chars), `bytes`, a generator, or a user type with
`__iter__` / `__next__`. The result is a new `list[T]` of the iterable's
element type (sema's `iter_element`). A non-iterable argument is a located
`ZAP4070` at the argument.

`sum(iterable[, start])` had the same gap for a `set`, `oset`, `dict`, variadic
tuple and `range` and now accepts them too.

## Rationale

Sema typed `sorted(<set>)` as `Unknown` (accepted) and lowering rejected it
with an unlocated `ZAP6001` ("sorted() expects a list, tuple, or bytes value").
`sum(<set>)` was the same. `sorted(set)` and `sorted(dict)` are among the most
common Python idioms.

Lowering collects the iterable into a fresh list with the same code path as
`list(iterable)` (`collect_iterable_to_list`), then sorts or reduces it. A
container whose element kind is static (`set`, `oset`, `dict`, variadic
tuple) keeps that kind when it is empty, so `sorted(set[str]())` is a
`list[str]`. Lists are still copied, and heaps, deques, mappings and bytes keep
their existing dedicated paths.

## Consequences

- `min` / `max` / `any` / `all` / `enumerate` / `zip` / `map` / `filter` /
  `str.join` still take only a list (located sema errors); tracked in #2492.
- `sorted` / `sort` of a non-orderable element without `key=` still fails in
  lowering (#2490), and `key=` cannot be a lambda or a builtin such as `len`
  (#2491).
