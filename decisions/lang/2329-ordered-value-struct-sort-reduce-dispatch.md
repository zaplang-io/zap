---
title: sort / sorted / min / max dispatch to an ordered value struct's __cmp__
status: Proposed
issue: 2329
pr:
date: 2026-12-07
domain: lang
supersedes:
superseded-by:
---

# sort / sorted / min / max dispatch to an ordered value struct's `__cmp__`

**Status:** Proposed

## Decision

`sort()` / `sorted()` and the iterable `min()` / `max()` builtins order a
`list[T]` whose element type `T` is an **ordered value struct** — one that
provides a three-way `__cmp__` via `@derive(Ord)` or hand-written (D-0047) — by
dispatching to that `__cmp__`, exactly as the `< <= > >=` operators do and as
CPython's `sorted` / `min` / `max` do over comparable objects.

- `sort()` / `sorted()` thread the element type's `__cmp__` as a comparator
  function pointer into a new runtime `zap_list_sort_cmp(list, cmpfn, reverse)`,
  the comparator counterpart of the word-compare `zap_list_sort_by`. The sort
  stays a **stable** bottom-up merge over an index permutation; `reverse=True`
  flips the order while preserving stability.
- `min()` / `max()` call `__cmp__` in their compiled reduce loop (via the same
  operator-dispatch path, `call_dunder`), replacing the fixed `i64`/`str`-word
  comparison for struct elements.
- `key=` remains an **optional** projection, never a requirement for an
  already-ordered type. An element type without `__cmp__` (no `@derive(Ord)`, no
  hand-written one) is still rejected, now with an actionable message naming
  `@derive(Ord)` and the `key=` escape hatch.

This makes `list[Uuid]`, `list[Date]`, `list[Time]` and every ordered value
struct sortable and reducible directly.

## Rationale

`@derive(Ord)` registers `__cmp__` and powers the relational operators, but the
list sort/reduce lowering predates that and ordered elements only by their raw
`i64` / `str` word, rejecting every `Elem::Struct` at lowering
(`ZAP6001`). The result was a surprising asymmetry: `a < b` worked on an ordered
struct while `[a, b].sort()` / `min([a, b])` did not — CPython has no such split.
Routing sort/reduce through `__cmp__` removes the asymmetry at its source rather
than asking every caller to pass `key=`.

Alternatives rejected:

- **Require `key=` for struct elements.** This is the current workaround; it
  diverges from CPython and from the operators, and there is no natural scalar
  key for a multi-field struct (the user would reconstruct the lexicographic
  comparison `__cmp__` already encodes).
- **A word compare of the struct pointer.** Meaningless (it orders by heap
  address) and non-deterministic — the latent bug this closes.
- **Sort structs in the C runtime like scalars.** The word-compare
  `zap_list_sort_by` is a GC leaf precisely because it never calls back into
  compiled Zap; a struct order *must* call the compiled `__cmp__`.

## GC safety

`zap_list_sort_cmp` calls back into compiled Zap (`__cmp__`), so — unlike
`zap_list_sort_by` — it must assume a moving collector may relocate the list's
backing buffer at the comparator's safepoint. It follows the proven discipline of
the struct-keyed dict (`zap_dict_*_fn_*`, which calls `__hash__`/`__eq__` the
same way): it holds no raw element pointer and no raw `data` base across a
comparator call, re-reading `dst->data[...]` fresh for every comparison, and
sorts an index permutation in plain `malloc` scratch (indices, not pointers —
relocation-immune). The gather/write-back runs after all comparisons, with no
callback, so it may cache. `min`/`max` run entirely in compiled code, keeping the
best/candidate struct pointers in allocas across the `__cmp__` safepoint.

## Scope and known siblings (reported, not fixed here)

Two other ordered-collection paths share the same pre-`@derive(Ord)` word-compare
limitation and reject struct elements. They are **not** a one-line arm of this
fix (each needs its own comparator-threading and a `key=`/`cmp=` surface), so
they are reported as separate issues and left out of this change:

- `heap[T]` (heapq, #76): `zap_heap_cmp` orders only `i64` / `str` / `f64`
  words; a struct element is rejected by `heap_orderable`.
- `bisect`: `zap_bisect_cmp` orders only `i64` / `f64` / `ptr` words; a struct
  element is rejected at lowering.

## Verification

- Host lowering tests (`crates/ir/tests/list_sort_ord_dispatch_2329.rs`): the
  sort/`sorted` struct path emits `zap_list_sort_cmp` + the element `__cmp__`
  comparator (never `zap_list_sort_by`); `min`/`max` invoke the element
  `__cmp__`; `key=` still uses the word compare; an unordered value struct errors
  with the `@derive(Ord)` message.
- Runtime golden (`tests/golden/list_sort_ord.{zap,expected}`, LLVM CI matrix):
  proves the actual ordering for a plain `@derive(Ord)` struct, a hand-written
  `__cmp__`, `list[Uuid]` / `list[Date]` / `list[Time]`, ascending + `reverse`,
  in-place vs copying, `min`/`max` with and without `default=`, duplicate
  stability, and empty / single-element lists.
