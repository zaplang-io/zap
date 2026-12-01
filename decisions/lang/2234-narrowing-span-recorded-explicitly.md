---
title: Optional narrowing is driven by an explicit per-span set, not an inferred type collision
status: Locked
issue: 2234
pr:
date: 2026-12-01
domain: lang
supersedes:
superseded-by:
---

# `Optional[T]` flow-narrowing is keyed on the checker's recorded decision

**Status:** Locked. Fixes #2234 (a core LLVM codegen regression). The inkwell
backend panicked `Found IntValue { "%field = load i1 …" } but expected
PointerValue` while compiling the prelude `Optional[T]` methods
(`is_some`/`is_none`/`unwrap`/`unwrap_or`, each a `match self`) for a **scalar**
payload (`bool`/`int64`/`float64`). It turned `main` red and blocked every
downstream package build (e.g. `zaplang-io/redis` `deadline_test` /
`streams_completion_test`, and the `zaplang-io/memcached` suite).

## Root cause

#2175 added `Optional[T] -> T` flow-narrowing through a `None`-guard. Lowering
decided *"this `Name` use is narrowed"* by reading the span-keyed sema type table
(`TypeMap::type_at`): if a `Name` whose binding is physically an `Optional` had a
concrete **non-`Optional`** type recorded at its span, lowering unwrapped the
physical `Optional` to its payload at that use. The stated assumption was *"the
only way the two disagree is a guard that ruled out `None`."*

That assumption is unsound. `Span` is a bare `{start, end}` byte range with **no
source discriminator**, and `TypeMap` is `HashMap<Span, Ty>`. The built-in
prelude is checked in the same byte-offset space as the user module, and on a
span collision the map keeps the **last** writer — the user expression (by
design, so monomorphization, keyed on user source, wins). So a user expression
whose byte span coincides with a prelude `Optional` method's own `self` token
overwrites `self`'s recorded type with the user type. When that type was
non-`Optional`, lowering treated the method's `self` as narrowed, unwrapped it to
its scalar payload, and the `match self` body then GEPed a field out of a scalar
(`load i1`/`load i64` fed to `into_pointer_value`) — the inkwell panic.

The collision is offset-sensitive, which is why it surfaced only now: #2204
(`gc.stats()`) added a `value struct MemStats` to the prelude, shifting every
subsequent prelude span — including `Optional.is_some`'s `self` (to byte
`6068..6072`) — onto a 4-byte user expression of type `bool` in large modules
like redis. A small module has no expression at that offset, so it never
collided (which is why isolated minimal reproducers compiled cleanly). #2204 was
the trigger; the defect is the #2175 inference reading a collision-prone table
for a decision that must reflect the checker's actual narrowing.

## Decision

The checker records the **span of every `Name` use it actually flow-narrowed**
in a dedicated set (`AnalysisFacts::narrowed_spans`), folded into
`TypeMap::narrowed` and queried by `TypeMap::is_narrowed`. Lowering's
`sema_narrows_optional` now returns `is_narrowed(span)` instead of re-deriving the
narrowing from `type_at`. A span is treated as narrowed only where the checker
installed a narrowing shadow (a real `None`-guard), so a prelude `Optional`
method's own `self` — which carries no guard — is never narrowed, regardless of
what user type collides onto its span. `is None` / `is not None` narrowing
(#2175) is unchanged in behaviour.

This is still span-keyed, so a residual collision is possible — but only against
a genuine **user narrowing site** (a `None`-guarded use), which is far rarer than
*any* non-`Optional` user expression, and when it happens both sides are
narrowings. The general fix (a stable per-node id so the prelude and user never
share a key) is the span-uniqueness hardening already tracked in the epic and
supersedes this; this decision removes the narrowing query from the collision
surface in the meantime.

## Consequences

- No new runtime, no new ZIR `Inst`, no change to the physical `Optional`
  representation or to #2175's observable narrowing.
- A `value struct` / any item added to the prelude can no longer make an
  unrelated `Optional` method mis-lower by shifting spans.
- Validation is codegen/CI (no local LLVM): the byte behaviour is the
  `optional_scalar_narrowing_2234` golden (every scalar-payload `Optional` method
  plus a live `None`-guard narrowing, and an `Optional[str]` pointer-payload
  contrast), run on the zap-ci LLVM-18 box under both collectors; the mechanism
  is host-tested — `zapc_sema_types::is_narrowed_is_explicit_not_type_derived_2234`
  (a non-`Optional` type at a span is not on its own a narrowing) and
  `zapc_sema::narrowing_span_is_recorded_for_guarded_use_2234` (a real guard is
  recorded). The end-to-end reproduction was redis `deadline_test` /
  `streams_completion_test` compiling green.
