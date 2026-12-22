---
title: A by-value tuple or value-struct result is copied to the heap wherever it outlives its call site
status: Accepted
issue: 2508
pr:
date: 2026-12-17
domain: runtime
supersedes:
superseded-by:
---

# A by-value tuple or value-struct result is copied to the heap wherever it outlives its call site

**Status:** Accepted.

## Decision

A tuple, or a value struct, whose fields are all non-aggregates uses the inline
layout (D-0051). It is returned by value into a stack slot that codegen hoists
to the caller's entry block. Each call site has one slot. Every later run of
that call overwrites it, and the slot is gone when the frame returns.

Lowering therefore stores a **heap copy** of such a value wherever it must
outlive the expression:

| Store | Copy rule |
|---|---|
| collection element, dict key or value, set member, `deque` / `heap` push, `map` / comprehension / sort-key / `heapq.merge`-key results | always, unless the value is a tuple display just built on the heap in the same block |
| struct field, tuple-display field, `Optional` payload | inline value struct, inline tuple or interface pair (value struct: also on an lvalue read, as before). This includes the single-pointer `Optional.Some(...)` and enum-variant form (#2552). |
| module global (initializer and reassignment) | always |
| channel send | always (also interface and `Any` values) |
| closure capture, a local persisted across `yield`, the yielded value, the running best key of `min` / `max(key=)` | inline aggregates |
| `b = a` where `a` names an inline tuple | copy (a value struct already copied on an lvalue read) |

A value passed by value across a call (`copy_for_pass`) is still not copied:
the by-value ABI already copies it.

## Rationale

Before this, a tuple call result stored in a loop kept the address of the
call's slot, so every element read the last iteration's value
(`r.append(kt(v))` printed `[(0, 2), (0, 2), (0, 2)]`), `sorted(key=kt)` saw
equal keys, and a value kept past its frame pointed at dead stack memory.
Value structs were already copied into collections and fields; tuples were
not, and channel sends, globals, generator frames and closures copied neither.

Copying at the store keeps the by-value calling convention and its speed for
the common case, a result used once and dropped. The fresh-display check
avoids a second allocation for `r.append((a, b))`.

## Consequences

- Storing a call result costs one small heap allocation, the same as storing a
  value struct.
- A closure now captures an inline tuple or value struct local by value, the
  same as an `int64` local.
