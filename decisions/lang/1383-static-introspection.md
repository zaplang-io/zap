---
title: Static introspection complements — dir, issubclass, static isinstance
status: Accepted
issue: 1383
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Static introspection complements — `dir`, `issubclass`, static `isinstance`

**Status:** Accepted — records the first, static-only slice of the #1383
introspection builtins, layered on the merged `Any` surface (epic #1724). It is
deliberately scoped to the pieces that need no new runtime machinery; the
remaining builtins are tracked follow-ups (below).

## Context

#1383 proposed the Python introspection family (`type`, `isinstance`,
`issubclass`, `callable`, `getattr`/`setattr`/`hasattr`/`delattr`, `dir`,
`vars`, `id`). Between the original design and this slice, the `Any` epic
(#1724) shipped most of it on `origin/main`:

- `type(x)` → a first-class `Type` handle (#1730), already folding a static
  receiver to its canonical descriptor.
- `isinstance(x, T)` on an **`Any`** receiver + `x as T` + catchable `TypeError`
  (#1727).
- `getattr`/`setattr`/`hasattr` as **runtime-name** access over an `@reflect`
  type, returning/accepting `Any`; catchable `AttributeError` (#1731).
- `vars(obj)` → `dict[str, Any]` over `@reflect` (#1732).
- `delattr` already **rejected** with a fixed-layout diagnostic (ZAP4095).

What remained of #1383 is the **static** complement — the queries decided
entirely from a value's known static type, with no `Any` box and no runtime
reflection graph. This ADR records the subset of that complement shippable
without new infrastructure.

## Decision

Three builtins, all compile-time in nature:

### `dir(T)` / `dir(structvalue) -> list[str]`

A freshly-allocated `list[str]` of the subject's member names, in declaration
order: a **struct's data-field names** or an **enum's variant names**. The
member set is a static property of the type, so lowering emits `zap_list_new`
plus one interned name constant per member (`zap_list_push_ptr`) — no `@reflect`
opt-in, no field table, no `Any`.

v1 accepts **any struct/enum type name** (`dir(Point)`, `dir(Color)`) and a
**struct value** (`dir(p)`). An **enum value** is rejected (ZAP4096) with a nudge
to the type-name form: mapping an enum value back to its enum from the erased
tier-1 tag / tier-3 tagged-struct ZIR type is deferred. Non-aggregate receivers
(scalars, collections, interfaces) are ZAP4096. Method names are not listed.

### Static-receiver `isinstance(x, T)`

The #1727 rule — "the first argument must be an `Any`" — is superseded. A
**statically-typed** first argument is now allowed: Zap knows the receiver's type
at compile time, so the test is decided then (it lowers to a descriptor-identity
compare, `AnyDescOf(desc(recv)) == AnyDescOf(desc(T))`, the same compare the
`Any` form uses). Because the outcome is fixed, the site raises the non-fatal
**ZAP5142** "statically decidable" advisory (suppressible with `# noqa`), unlike
Python where this is a genuine runtime branch.

### `issubclass(A, B) -> bool`

A fully static type/type subtype test. Both operands are **type names**, not
values. `issubclass(A, B)` is true iff:

- `A` and `B` are the same type; or
- `B` is an interface and `A` conforms to it — a **struct/enum** by structural
  conformance (D-0016), a **refining interface** by its supertype closure
  (D-0139).

Zap has no concrete-type inheritance, so any non-identity relation goes through
an interface `B`; distinct structs are never subtypes of one another, and a
non-interface `B` only matches `A == B`. A value argument, or a non-type operand,
is ZAP4096.

The value is **interface conformance, which only the checker computes**
(`conforms` / refinement walk). Lowering has no signature-checked conformance
oracle — it builds itables by name only — so re-deriving the answer there would
be a second, divergence-prone implementation. Instead the checker folds the
boolean and records it in `AnalysisFacts::const_bools`, carried to lowering
through the existing `TypeMap` channel (keyed by the `issubclass` callee span,
the one span both layers share for the call); lowering emits it as an `i1`
constant and evaluates nothing at runtime. On the bare host lowering path (no
analysis facts) the constant is absent and lowering errors rather than guessing —
the normal compile / `zap ir` / codegen paths always thread a populated map.

Scope and boundaries:

- The **`Any`-receiver** form (#1727) is unchanged and does **not** warn.
- A **`Type` handle** second operand (#1730) with a static receiver is a genuine
  runtime descriptor compare (the handle's descriptor is only known at run
  time), so it type-checks and does **not** warn.
- A receiver whose static type has **no canonical descriptor** (a tuple, a
  function value) is rejected (ZAP4093).
- An **interface target** (`isinstance(x, SomeIface)`) needs a *conformance*
  decision rather than descriptor identity, and is a tracked follow-up: it is
  rejected (ZAP4093) with a specific message.

## Rationale

- **Reuse the `Any` descriptor substrate, add no machinery.** `dir` reuses the
  list-construction and string-constant lowerings; static `isinstance` reuses
  `any_desc_for_ty` + `ICmp` (identical to the `Any` path, only the *source* of
  the receiver descriptor differs: `AnyDescOf` fold vs `AnyGetDesc` box read).
  No new `Inst`, no new runtime entry point — so no codegen surface that only
  LLVM CI can catch.
- **One meaning per name across receivers.** `isinstance` and `type` mean the
  same thing whether the receiver is `Any` or statically typed; the only
  difference is where the descriptor comes from.
- **Lint rather than reject a decidable test.** A static `isinstance` is legal
  and well-defined; flagging it (ZAP5142) documents that Zap decided it, nudging
  toward an `Any` value for a real runtime test, without breaking code.
- **Descriptor identity, not conformance, in v1.** Descriptor identity is
  exactly what the `Any` machinery already provides. Interface conformance is a
  sema-only relation with no clean cross-layer channel into lowering yet;
  bundling it here would duplicate conformance logic and risk divergence, so it
  is split out.

## Consequences

- `isinstance` on a concrete value is no longer a ZAP4093 error (the #1727 test
  `isinstance_requires_an_any_receiver` was retired accordingly).
- Arguments stay **positional** (`isinstance(x, T)`, `dir(x)`, `issubclass(A, B)`):
  Python-builtin shape, nothing to bind by name, so `seam_sigs.rs` is unchanged.
- A general checker→lowering constant-fold channel now exists
  (`AnalysisFacts::const_bools` → `TypeMap::const_bool_at`), reusable by future
  compile-time folds beyond `issubclass`.
- New diagnostics: **ZAP4096** (invalid introspection argument — `dir` /
  `issubclass`) and **ZAP5142** (statically-decidable `isinstance`, a warning).

## Tracked follow-ups (NOT in this slice)

- **`callable(f)`** — needs sema to actually type function values. Today
  `resolve_type` maps a `fn(...)->...` annotation to `Ty::Unknown` (a deliberate
  deferral, D-0067: "sema stays permissive … the lowerer owns the real
  signatures via `Ty::Func`"), so a fn-valued binding is indistinguishable from
  an error value in sema. A sound `callable` needs a real `Ty::Func` in sema (a
  new `Ty` variant rippling through every exhaustive match) — a separate feature,
  not bundled here. A guessing version that mis-answers `callable(fn_value)` is
  not acceptable.
- **`dir` on an enum value**, and **`dir` listing methods / interface members**.
- **Static `isinstance` against an interface** (conformance) and the
  **enum-variant runtime refinement**.
- **`getattr`/`setattr`/`hasattr` with a compile-time-constant name** as a
  zero-cost typed field access on a plain (non-`@reflect`) struct — changes the
  meaning of the merged `@reflect` accessors, so it wants its own decision.
- **`id(x)`** — object identity under a moving GC; its own GC-subsystem issue.

<!-- Related: epic #1387 (Python-builtin parity); the `Any` epic #1724 and its
subs #1727/#1730/#1731/#1732; compile-time reflection #1257. -->
