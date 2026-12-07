---
title: heap[T] and bisect dispatch to an ordered value struct's __cmp__
status: Proposed
issue: 2338, 2339
pr:
date: 2026-12-07
domain: lang
supersedes:
superseded-by:
---

# `heap[T]` and `bisect` dispatch to an ordered value struct's `__cmp__`

**Status:** Proposed

## Decision

`heap[T]` (heapq, D-0057) and the `bisect` module order a `T` that is an
**ordered value struct** — one providing a three-way `__cmp__` via `@derive(Ord)`
or hand-written (D-0047) — by dispatching to that `__cmp__`, exactly as the
`< <= > >=` operators do, as `sort`/`sorted`/`min`/`max` do (#2329), and as
CPython's `heapq` / `bisect` do over comparable objects. These are the two
sibling ordered-collection paths left behind by #2329.

- **`heap[T]` (#2338).** `heap[T]()` and the O(n) heapify `heap[T](xs)` thread
  the element type's `__cmp__` as a comparator function pointer into new
  comparator runtime entry points (`zap_heap_new_cmp`, `zap_heap_from_list_cmp`),
  storing it on the `ZapHeap` exactly how a struct-keyed dict stores its
  `__hash__`/`__eq__`. `push`/`pop`/`peek`/`replace`/`pushpop` sift through that
  comparator; `heap.nlargest`/`nsmallest` without a `key=` over a struct list use
  `zap_heap_topk_cmp`. The heap element word is a pointer, so the precise-GC
  tracer marks every live element word for the new comparator kind as it already
  does for `str` elements.
- **`bisect` (#2339).** `bisect_left`/`bisect_right`/`insort_left`/`insort_right`
  thread `__cmp__` into new `zap_bisect_*_fn` entry points, the comparator
  counterparts of the word-compare `_i64`/`_ptr`/`_f64`.

A value struct without `__cmp__` (no `@derive(Ord)`, no hand-written one) is
still rejected, now with an actionable message naming `@derive(Ord)`. An
anonymous aggregate (a tuple, a view) stays rejected as before — it has no
`__cmp__` and no ordering. `cmp=`/`key=` surfaces are unchanged.

## Rationale

`@derive(Ord)` registers `__cmp__` and powers the relational operators, but the
`heap` and `bisect` lowerings predate it and ordered their elements only by the
raw `i64`/`str`/`f64` word, rejecting every `Elem::Struct` at lowering. The
result was the same surprising asymmetry #2329 removed for `sort`/`min`/`max`:
`a < b` worked on an ordered value struct while `heap[T]`/`bisect` over it did
not. #2329 fixed `sort`/`sorted`/`min`/`max` and explicitly deferred these two
siblings because neither is a one-line arm of that change — each needs its own
comparator-threaded runtime. This closes that gap so every ordered-collection
surface agrees with the operators and CPython.

The comparator is threaded and invoked under the proven moving-GC discipline of
the struct-keyed dict and the #2329 comparator sort: a routine that calls back
into compiled `__cmp__` holds no raw backing-buffer base across the callback
(the sift / search loops re-read `obj->data` after every comparison), index and
search scratch live in relocation-immune storage, and because a hand-written
`__cmp__` may raise, the compiled call sites that sift are emitted as `invoke` so
a surrounding `try` catches. The comparator itself is a static code pointer, so
storing it on the collection needs no GC care.

## Alternatives rejected

- **Require `key=` for struct elements.** Rejected for the same reason as #2329:
  an already-ordered type should not need a projection CPython does not ask for,
  and it would keep the operator/collection asymmetry.
- **A general `cmp=` comparator argument.** Out of scope; the ordered-type case
  should not wait on that surface, and `__cmp__` already carries the ordering.

## Consequences

`heap[Uuid]`, `heap[Date]`, `bisect` over a sorted `list[Uuid]`, and any
`@derive(Ord)` / `__cmp__` value struct now work directly. The word-compare
paths for scalars/str are unchanged (the struct dispatch is additive). The new
runtime entry points are the only new surface; no language syntax changes.
