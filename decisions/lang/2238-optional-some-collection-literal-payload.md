---
title: Optional.Some(collection literal) adopts the declared payload element type
status: Accepted
issue: 2238
pr:
date: 2026-12-01
domain: lang
supersedes:
superseded-by:
---

# Optional.Some(collection literal) adopts the declared payload element type

**Status:** Accepted

## Decision

Sema accepts a collection literal passed through `Optional.Some(...)` into a
declared `Optional[list/dict/set/...[T]]` when the literal's untyped-numeric
leaves concretize to the declared element type — the same acceptance the
*unwrapped* position already grants (`list[float64] xs = [2.0, 1.0]`). So
`Optional.Some([2.0, 1.0])` type-checks against `Optional[list[float64]]`,
`Optional.Some([1, 2, 3])` against `Optional[list[int64]]` **and**
`Optional[list[int32]]`, and the dict / set / empty-list / nested variants
likewise.

`Optional` invariance on **concrete** payloads (#1452, with #1379/#1407) is
unchanged: a genuinely concrete `Optional[list[int32]]` value still does not match
`Optional[list[int64]]`, and a concrete scalar `Optional[int32]` still does not
match `Optional[int64]`.

Mechanically: the payload-aware `Optional`→`Optional` arm of `assignable`
(`crates/sema_types/src/lib.rs`) switches from the exact
`payload_wildcard_match` to a new source-directional
`optional_payload_assignable`, which admits exactly one relaxation over exact
equality — an **untyped numeric-literal leaf** of the source payload
(`UntypedInt`/`UntypedFloat`) concretizing to its target counterpart via
`assignable` — and recurses structurally through `list`/`set`/`dict`/`tuple`/
nested `Optional`. `Unknown`/`Func` stay wildcards. The symmetric `TypeVal`
invariance (#1527) is untouched.

## Rationale

The regression came from #1452 replacing the opaque, payload-erased
`Named("Optional")` with the payload-aware `Ty::Optional(T)`. Under the opaque
type `Optional.Some(anything)` matched any `Optional[...]` (unsound); #1452
correctly tightened this to a payload comparison, but used **exact** equality.
A collection literal's element type is `list[float]` (`list[UntypedFloat]`)
because `default_type` does not recurse into collections, so the exact rule
rejected `Optional[list[float]]` against `Optional[list[float64]]` — even though
the only difference is an untyped literal with every right to adopt the
context width, which the direct `list[float64] xs = [2.0]` already exploits.

Two alternatives were rejected:

- **Default float list literals to `list[float64]` eagerly** (one of the issue's
  questions). This would wrongly fix the width before context is known, breaking
  `Optional[list[float32]]`-style narrowing and diverging from how the direct
  position behaves. The literal must adopt context, not pre-commit.
- **Relax `Optional` to covariant / use `assignable` wholesale on payloads.**
  This would reopen the exact unsound hole #1452 closed — a concrete
  `Optional[list[int32]]` would silently flow into `Optional[list[int64]]`. The
  relaxation is therefore scoped to *untyped-literal leaves only*; a
  concrete-vs-concrete leaf still requires exact equality.

The relaxation is kept in lockstep with IR lowering, the #1452 operational
invariant ("sema and lowering accept/reject the identical set"). Lowering already
threads the declared element context into the `Optional.Some(...)` argument's
literal (the niche `Some` payload is lowered via `expr_coerced` against its type,
`crates/ir/src/lower/enums.rs`) and coerces the elements to the declared width, so
`check_optional_payload` sees matching monomorphized payloads. This was verified
with `zap ir` (host-only lowering, no LLVM): the `float64`/`int64`/`int32`/dict/
set/empty/nested forms all lower with no backstop error, and `assignable`'s
untyped→concrete rules reject the illegal crossings (`float`-list → `int`-list)
exactly as lowering does one level down.

## Consequences

- `Optional.Some(<collection literal>)` now type-checks at the sema / `check` /
  LSP layer wherever the unwrapped literal would, unblocking the reported
  `zaplang-io/otel` `create_histogram(... Optional[list[float64]] ...)` call
  (otel#21) and any float/int-list `Optional.Some([...])` site.
- Concrete-payload invariance is preserved; no new concrete widening is added.
- Scoped to untyped-literal leaves and source-directional, so `TypeVal`
  invariance and the `Optional`-to-`Optional` identity for concrete payloads are
  unchanged.
- No new ZIR `Inst`, runtime call, or monomorph name; accepted programs are
  byte-identical to what lowering already produced.

### Known separate limitation (reported, not fixed here)

A **scalar** untyped literal does not adopt a *narrower* width through
`Optional.Some(...)`: `Optional[float32] x = Optional.Some(2.0)` and
`Optional[int32] x = Optional.Some(5)` are rejected (`ZAP4001`), although the
direct `float32 x = 2.0` is accepted. This is a different mechanism —
`check_variant_construction` eagerly `default_type`s a *scalar* payload
(`Some(2.0)` → `float64`) before assignability runs, so the literal is already
concrete `float64` (a collection literal's leaf survives because `default_type`
does not recurse into collections). Fixing it means not pre-defaulting the scalar
payload, which touches the sema↔lowering payload-defaulting lock-step and is out
of scope for this front-end type-relation fix. It is pinned as current behaviour
by the test suite so a future fix flips it deliberately.

<!-- Core: payload_wildcard_match → optional_payload_assignable for the
     Ty::Optional arm of assignable in crates/sema_types/src/lib.rs (TypeVal arm
     unchanged). Tests: crates/sema/tests/optional_some_payload_infer_2238.rs,
     crates/ir/tests/optional_some_collection_payload_2238.rs. Builds on
     decisions/lang/1452-sema-optional-payload.md,
     decisions/lang/1379-bigint-optional-payload.md,
     decisions/lang/1407-optional-payload-variance.md. -->
