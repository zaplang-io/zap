---
title: Function-value typing in sema (Ty::Func) + callable()
status: Accepted
issue: 1383
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Function-value typing in sema (`Ty::Func`) + `callable()`

**Status:** Accepted — unblocks and ships the `callable` follow-up deferred by
`decisions/lang/1383-static-introspection.md`, by giving sema the function-value
type it lacked. Builds on first-class functions (I#163, D-0067) and the #1383
checker→lowering const-fold channel.

## Context

`callable(f)` could not be implemented soundly because sema had **no type for a
function value**: D-0067 deliberately kept sema permissive by resolving every
`fn(...)->...` to `Ty::Unknown` ("sema stays permissive … the lowerer owns the
real signatures via `Ty::Func`; full bidirectional checking is a clean
follow-up"). So a function value was indistinguishable from an error value, and
`callable` would have had to guess. The IR already carries `Ty::Func(idx)`; only
sema was missing the type.

## Decision

Two parts.

### 1. `Ty::Func(Box<FnSig>)` in sema — identity, not (yet) checking

Add a `Ty::Func` variant to `sema_types::Ty`, carrying the call signature
(`FnSig`: parameter types + return). `resolve_type` maps a `fn(P, …) -> R`
annotation to it (absent `->` → `Ty::Unit` return), and a **bare free-function
name used as a value** infers to its `Ty::Func` (from the function registry)
instead of `Ty::Unknown`.

**Assignability stays permissive (interim).** A `Ty::Func` is assignable to and
from anything, exactly as the `Ty::Unknown` modeling it replaces, so **no
first-class-fn program regresses**. The variant adds only *identity* — a value's
function-ness is now visible to `callable` (and to future checking) — not
signature-compatible checking. Equality (`==`) is structural over the signature.
`Ty::Func` has no spellable generic-argument AST form (`to_ast_type` → `None`,
fail-closed like the old `Unknown`), and no canonical descriptor (`any_boxable`
→ false), so it is not an `Any` payload and does not reach monomorphization; its
IR form is reconstructed from `ir_core::Ty::Func`. No new `Ty` match arm was
required beyond `display`/`to_ast_type` (every other `Ty` match carries a `_`),
and there is **no IR/codegen/GC change**.

Full signature-compatible checking (reject `fn(int64)->bool` where
`fn(str)->bool` is expected) was intentionally **not** in this change; it ships
as its own slice now that sema carries the structural signature — see
decisions/lang/1383-fn-sig-check.md.

### 2. `callable(x) -> bool`

A compile-time constant: Zap knows statically whether a value is callable.
`callable(x)` is true iff `x` is

- a `lambda` literal,
- a non-local name that is a **free function**, a **built-in**, or a
  **constructible type** (a `struct`/`enum`), or
- any expression whose inferred type is a function value (`Ty::Func`) — which now
  includes a function-valued local/parameter/field.

Everything else — a concrete non-function value, an interface or primitive type
name, an unknown name (also reported by the inference fall-through) — is false.
The boolean is folded in the checker and carried to lowering through the #1383
`AnalysisFacts::const_bools` → `TypeMap::const_bool_at` channel (shared with
`issubclass`); lowering emits an `i1` constant and evaluates nothing.

## Rationale

- **Smallest sound step to `callable`.** `callable` needs sema to *distinguish* a
  function value, nothing more. Adding `Ty::Func` with permissive assignability
  achieves that without the large, rippling type-system tightening — which stays
  a separate, opt-in follow-up.
- **Behavior-preserving.** Permissive assignability means every program that
  compiled under the `Unknown` model still compiles; the only observable changes
  are that `callable` now answers, a function value prints as `fn(...)->...` in
  diagnostics, and `==` on two function types is structural.
- **Single source of truth.** `callable`'s classification lives only in the
  checker; lowering reads the folded constant rather than re-deriving it (same
  discipline as `issubclass`).

## Consequences

- `callable` is live; `decisions/lang/1383-static-introspection.md`'s `callable`
  follow-up is resolved.
- `FnSig` / `ParamInfo` gained `Debug`/`PartialEq` derives (required by `Ty`'s).
- Interim-permissive assignability was a deliberate, documented gap: a wrongly-
  typed function assignment was not yet rejected at check time. Now closed by
  decisions/lang/1383-fn-sig-check.md (the remaining half of D-0067): a concrete
  signature mismatch is a check-time error, while `assignable` itself stays
  permissive (the tightening lives in `coercible`).
- `callable` on a bound method expression (`obj.method` without a call) and on a
  primitive type-value (`Type[T]`, #1527) returns false today — refine if a use
  case appears.

<!-- Related: first-class functions I#163 / D-0067; #1383 static introspection
(decisions/lang/1383-static-introspection.md); the #1383 const-fold channel. -->
