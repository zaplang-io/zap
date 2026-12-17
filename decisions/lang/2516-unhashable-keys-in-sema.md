---
title: An unhashable dict key or set / oset element is rejected in sema
status: Accepted
issue: 2516
pr:
date: 2026-12-17
domain: lang
supersedes:
superseded-by:
---

# An unhashable dict key or set / oset element is rejected in sema

**Status:** Accepted.

## Decision

Sema reports `ZAP4024` at the annotation, display or constructor when a
`dict` key, a `set` / `oset` element, or the key of `collections.Counter` /
`defaultdict` / `OrderedDict` / `ChainMap` is:

- a mutable collection — `list`, `dict`, `set`, `oset`, `deque`, `heap`,
  `bytearray`, `channel` — or a tuple / `Optional` holding one;
- a struct without both `__hash__` and `__eq__` (D-0047). A value struct
  derives them when every field is hashable (D-0139); otherwise the message
  names the first unhashable field.

Tier-1 and tier-3 enums, exceptions (hashed by identity) and the hashable
scalars stay accepted. Lowering keeps its key plan as the backstop.

## Rationale

Python raises `TypeError: unhashable type` at run time; Zap can say so at
compile time. Without the check, `dict[list[int64], V]` compiled because a
nested-collection key fell back to the `str` key path, hashing a list pointer
as a string; the other shapes failed in lowering with no position. A plain
reference struct is not hashed by identity (as a Python object would be):
D-0047 makes `__hash__` / `__eq__` explicit, and that is kept.
