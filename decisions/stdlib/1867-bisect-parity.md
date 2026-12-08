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

The four operations accept `(a, x, lo=0, hi=None, *, key=None)`. Both bounds
can be positional or named. An omitted `hi`, `None`, or `-1` uses the
current length, matching CPython's C accelerator. Its pure-Python fallback
treats explicit `-1` as a literal bound. The range is half-open. A negative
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

## Key projection (#1869)

`key` is keyword-only. It accepts a unary function, including a lambda or
closure, or `None` to use the element ordering. A search takes an already
projected `x`; insertion projects `x` once and inserts the original value.
Each probe projects just the element it reads. A callback failure propagates
before bisect performs an insertion.

## Indexed sequences (#1872)

Search accepts lists, deques, homogeneous fixed and variadic tuples, strings,
bytes, bytearrays, ranges, and one-dimensional arrays. Strings are indexed by
Unicode scalar, so an unkeyed string search takes a `char`. Bytes and
bytearrays yield byte values as `int64`. A user-defined sequence supplies
`__len__() -> int64` and `__getitem__(int64) -> T`. Sequence elements are
read at the probe indices without taking a copy.

Insertion also requires `insert(int64, T)`. Lists and deques supply this
method. Inserting into a full bounded deque raises `IndexError`; no item is
discarded. An empty search window still passes its insertion index to the
underlying method.

The language-level range value contract is recorded in
[Range expressions produce immutable indexable values](../lang/1872-range-values.md).
