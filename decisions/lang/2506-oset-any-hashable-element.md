---
title: oset takes any hashable element, as set does
status: Accepted
issue: 2506
pr:
date: 2026-12-17
domain: lang
supersedes:
superseded-by:
---

# `oset` takes any hashable element, as `set` does

**Status:** Accepted.

## Decision

`oset[T]` accepts every element type `set[T]` accepts: integers, `bool`,
`char`, enums, `str`, `bytes`, `float64`, structs with `__hash__` / `__eq__`
(`@derive(Hash, Eq)`), tuples and `Optional`s of those. Membership uses the
same hashing as a `set` member:

- a struct / tuple / `Optional` hashes through its `__hash__` / `__eq__`
  function pointers;
- a float is canonicalized (`-0.0` and `0.0` are one member; the first one
  added is kept for iteration) and a NaN raises `ValueError` (D-0138);
- a bare `T` (and a bare `None`) is a member of an `oset[Optional[T]]`
  (#2486).

An added struct or tuple is stored as a heap copy (#2508).

## Rationale

Python's insertion-ordered set is `dict.fromkeys`, which accepts any hashable
element, so rejecting these in sema (the other option in the issue) would keep
a gap. The runtime already had the struct-key `set` path; the `oset` composes
its membership `set` with an order `list`, so it reuses it.

## Consequences

- New runtime entry points `zap_oset_{add,contains}_{fn,f64}` and
  `zap_oset_get_f64`; `zap_oset_new` takes two more kind tags.
- A struct with no `__hash__` is rejected as a `set` member is (D-0047).
