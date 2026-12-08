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
