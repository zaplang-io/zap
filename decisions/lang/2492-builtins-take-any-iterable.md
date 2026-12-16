---
title: min, max, any, all, enumerate, zip, map, filter and str.join take any iterable
status: Accepted
issue: 2492
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# `min` `max` `any` `all` `enumerate` `zip` `map` `filter` `str.join` take any iterable

**Status:** Accepted.

## Decision

Each of these builtins accepts any iterable where it took only a list: a set,
a dict (its keys), a fixed or variadic tuple, a `range`, a `str` (its
characters), a generator, a heap / deque, or a user type with `__iter__`.
They behave as in Python:

- `any` / `all` test each element's truthiness (any element type, not only
  `bool`);
- `filter(None, xs)` keeps the truthy elements;
- `enumerate(xs[, start])` and `zip(a, b, ...)` are values too (a list of
  tuples), not only `for`-loop headers;
- `",".join("abc")` joins the characters.

A non-iterable argument is a located `ZAP4070`.

## Rationale

`sorted()` and `sum()` already collected any iterable (#2485); the same
`list(iterable)` path (`iterable_as_list` in lowering, `iter_element` in sema)
serves the rest, so every builtin agrees on what "iterable" means.

`map` / `filter` / `enumerate` / `zip` stay materialized lists (the
`reversed` model, #1390), not lazy iterators: they compose with `for`,
`list()`, `len()` and indexing as before. A lazy iterator form is a separate
decision.

## Consequences

- `enumerate` / `zip` values are lists of tuples, so `len(zip(a, b))` works
  where Python would need `list(...)`; this is a superset, not a conflict.
