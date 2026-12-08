---
title: Bisect parity
status: Accepted
issue: 1867
pr: 2349
date: 2026-12-08
domain: stdlib
supersedes:
superseded-by:
---

# Bisect parity (#1867)

## Bounds and aliases (#1868)

The four operations accept `(a, x, lo=0, hi=None)`. Both bounds can be
positional or named. An omitted `hi`, `None`, or `-1` uses the current
length, matching CPython's built-in. The range is half-open. A negative
`lo` raises `ValueError`. An actual probe beyond the end raises
`IndexError`. An empty search window returns `lo`, and list insertion
past the end appends. `bisect` aliases `bisect_right` and `insort` aliases
`insort_right`.

## Ordered element types (#1871)

Search and insertion use lexical order for bytes, including embedded zero
bytes, and `False < True` for bools. A payload-free enum uses its backing
order or its declared `__cmp__`. Fixed tuples of comparable fields compare
lexicographically. These tuples also satisfy a `Comparable` generic bound
when each field satisfies it.
