---
title: The implicit Some(T) lift requires a payload coercible to T
status: Accepted
issue: 2468
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# The implicit `Some(T)` lift requires a payload coercible to `T`

**Status:** Accepted. Tightens #1265.

## Decision

A bare (non-`Optional`) value is accepted where an `Optional[T]` is expected
only when it is coercible to `T`. The value is wrapped as `Some(value)`.

- `Optional[int64] z = "w"`, `opt("x")` and `opt(m="x")` for an
  `Optional[int64]` parameter are rejected. So are a `return`, a struct field, a
  method argument and a collection element of that shape. Each gets the
  diagnostic the plain `T` slot would give (ZAP4001 / ZAP4021 / ZAP4022 /
  ZAP4003 / ZAP4064) and names `Optional[T]`.
- A float or a narrowing integer into `Optional[int64]` / `Optional[int32]` is
  rejected too, like `int64 x = 1.5` and `int32 x = <int64>`.
- Widening and untyped literals still lift: `int32` into `Optional[int64]`, and
  `5` into `Optional[float64]`. A payload-less `Optional` (payload `Unknown`)
  still takes any value.
- The locked #1379 rule (a `bigint` is not implicitly a fixed-width payload)
  now follows from the same check instead of a special case.

## Rationale

#1265 left the lift permissive on the assumption that lowering converts any
bare payload. It does not. A `str` bound to `Optional[int64]` was stored as
the `int64` payload. Python with a type checker rejects these, and Zap's own
unwrapped rule (`int64 x = "w"`) already does.

## Consequences

Programs that relied on a lossy conversion into an `Optional` payload now need
an explicit conversion, `int64(x)`. The in-tree test that pinned the old
permissive behavior was rewritten to pin the new rule.
