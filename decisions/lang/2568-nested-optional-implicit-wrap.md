---
title: A bare payload lifts through every layer of a nested Optional
status: Locked
issue: 2568
pr:
date: 2026-12-23
domain: lang
supersedes:
superseded-by:
---

# A bare payload lifts through every layer of a nested Optional

**Status:** Locked

## Context

Sema's bare-payload lift (#1265) is recursive: `coercible(T, Optional[P])`
asks `coercible(T, P)`, so a bare `5` was already admitted wherever an
`Optional[Optional[int64]]` is expected. Lowering built only the innermost
`Some`. The outer frame of its `Optional` coercion (`expr_collection_context`)
then saw an `Optional[int64]` value where an `Optional[Optional[int64]]` was
expected. The #1407 payload-mismatch backstop rejected it with a `ZAP4001` that
had no source location and printed mangled names (`Optional$Optional$int64`).
Parameters, defaults, bindings, returns, constructor fields, field assignment,
list/dict elements, function-typed payloads and interface payloads all failed
the same way.

The same path also hid a miscompile. The "concrete struct into an interface
payload" arm of `opt_payload_source` matched an `Optional` value, because an
`Optional` is a struct/enum. So `Optional.Some(a)` with `a: Optional[I]`,
lowered against `Optional[Optional[I]]`, had its `Optional[Optional[I]]` value
`ifacemake`'d into an `I` fat pointer inside the recursion.

## Decision

Option 1 of the issue: **lowering wraps as many layers as the target needs**,
for exactly the values sema admits.

- A bare payload `T` into `Optional^n[T]` becomes `Some^n(T)` in every
  type-contextual position. The implicit form allocates exactly what the
  spelled-out `Optional.Some(Optional.Some(...))` does.
- A literal `None` is the outermost `None` (unchanged, #1075).
- An `Optional[T]` *value* is **not** a bare payload and is never re-wrapped
  into `Some(Some(..))`. Sema rejects it (#1452) at its own span. The lowering
  backstop rejects it too. Lowering tells the two apart because each frame of
  the `Optional` recursion reports whether *it* built the value by an implicit
  wrap; only such a value is wrapped again by the enclosing frame.
- An `Optional` value is never a concrete implementer of an interface payload
  (the miscompile above).
- The #1407 backstop now carries the offending expression's span and names both
  types in source spelling (`Optional[Optional[int64]]`). `source_ty_name`
  renders an `Optional` recursively from its layout.

No outer-`None` vs `Some(None)` ambiguity arises. The wrap applies only to a
non-`Optional` source and `None` keeps its existing meaning. So this is a
lowering fix that makes lowering agree with sema, not a new language rule.

## Consequences

- Programs sema already accepted now compile and run:
  `Optional[Optional[int64]] x = 5`, `f(5)` into an `Optional[Optional[int64]]`
  parameter, `return 5`, `[5, None]`, `Box(v=5)`, a function value into
  `Optional[Optional[fn(str) -> int64]]`, and a concrete struct into
  `Optional[Optional[SomeInterface]]`.
- Zap keeps nested `Optional` layers distinct, unlike Python's `typing`, which
  flattens `Optional[Optional[T]]`. This is documented in SPEC §4.6 and
  `docs/PYTHON_DIFFERENCES.md`.
- Tests: `crates/ir/tests/nested_optional_wrap_2568.rs` (ZIR),
  `crates/sema/tests/nested_optional_2568.rs` (sema contract), golden
  `tests/golden/nested_optional_wrap_2568`.
