---
title: Enum-value introspection — dir(enumvalue), static enum isinstance, and the tier-1 runtime-recovery scope
status: Accepted
issue: 2190
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Enum-value introspection — `dir(enumvalue)` + static enum `isinstance` + tier-1 runtime scope

**Status:** Accepted — records the enum-*value* slice of the #1383 introspection
family, a follow-up to the static-introspection ADR
(`decisions/lang/1383-static-introspection.md`), which deferred both pieces. It
ships the two parts decided entirely from a value's **known static enum type**
and records the **final, locked decision** on the one part that is genuinely
runtime: recovering a **tier-1** enum's type from a value at run time is
**unsupported by design** (not a pending representation follow-up). This
**closes #2190**; the orthogonal variant-syntax question is split into #2212.

## Context

#1383 shipped `dir(T)` / `dir(structvalue)` and the static-receiver
`isinstance(x, T)` fold. Two enum-value cases were deferred because the ADR
assumed the enum identity had been *erased* from the value's ZIR type:

1. **`dir(enumvalue)`** — an enum value was rejected (ZAP4096) with a nudge to
   the type-name form (`dir(Color)`).
2. **enum-value `isinstance`** — a statically-typed enum receiver was rejected
   for a **tier-1** enum (its type is not `any_boxable`), so `isinstance(c,
   Color)` did not type-check.

The deferral rationale (recovery "from the erased tier-1 tag / tier-3 tagged
struct ZIR type") turned out to be **too pessimistic for the static cases**: an
enum value's member set and its static type are known at compile time, so
neither static case needs runtime type recovery at all.

## Decision

### `dir(enumvalue) -> list[str]`

An enum **value** now lists the same variant names (then method names, #2188) as
`dir(EnumType)`. The member set is a static property of the enum type, so
lowering recovers the enum **name** from the value's ZIR type and looks the
member list up in the precomputed `dir_members` table — exactly as the struct
value form already does:

- a **tier-1** enum value carries `Ty::Enum(enum_id)`; the enum registry maps
  `enum_id` back to the enum name;
- a **tier-3** enum value is a tagged-struct pointer `Ty::Struct(sid)`; the
  registry maps `sid` (its `EnumLow::sid`) back to the enum name, so `dir` lists
  the **variants**, not the synthetic tagged-struct fields.

No `type_at` thread, no runtime reflection graph, no new `Inst` — and it works on
the bare host-lowering path (empty `TypeMap`), so the IR is pinned host-side.

### Static-receiver `isinstance(enumvalue, T)`

A statically-typed enum receiver against a **type name** is now accepted and
decided at compile time: `isinstance(e, T)` is true iff `T` is that same enum, or
an interface the enum conforms to (D-0016 / D-0139) — the `issubclass` relation.
The outcome is folded to a compile-time `bool` recorded in
`AnalysisFacts::const_bools` and read back by lowering through the `TypeMap`
(keyed on the callee span), the **same channel** `issubclass`, `callable`, and
the #2189 interface fold use. The site raises the non-fatal **ZAP5142**
"statically decidable" advisory, like every other static `isinstance`.

Crucially, this fold needs **no runtime descriptor**, so it covers **both tiers**
uniformly — including a **tier-1** enum, which has no `AnyDesc` leaf and is not
`any_boxable`, and therefore cannot take the descriptor-identity compare the
struct / scalar / tier-3 path uses. (A tier-3 enum could take that compare, but
folding it through the same channel keeps one code path for all enum receivers.)

## Rationale

- **The static cases are not a recovery problem.** Both the member set (`dir`)
  and the type test (`isinstance`) are functions of the static enum type, which
  sema and the enum registry already know. The ZIR type is not as "erased" as the
  #1383 ADR assumed: `Ty::Enum(enum_id)` names the enum, and a tier-3 tagged
  struct's `sid` round-trips through the registry.
- **Fold, don't fabricate a descriptor.** A tier-1 enum is a bare integer
  discriminant with no per-type descriptor. Rather than invent one (a
  representation change — see below), the static test is folded to a constant,
  which is sound precisely because the answer is statically known. This reuses
  the existing const-fold channel and adds no machinery.
- **One path for all enum receivers.** Routing both tiers through the const-fold
  avoids a tier-dependent split (descriptor compare for tier-3, fold for tier-1)
  and the divergence risk that would carry.

## Consequences

- `dir(enumvalue)` and `isinstance(enumvalue, TypeName)` type-check for tier-1
  and tier-3 enums; the enum-value `dir` rejection (ZAP4096) and the tier-1 enum
  `isinstance` rejection (ZAP4093) are gone.
- Arguments stay positional; `seam_sigs.rs` is unchanged.
- No new diagnostics, no new `Inst`, no runtime entry point, no codegen surface —
  so nothing here is only catchable by the LLVM CI build.

## Decision (locked): tier-1 runtime type recovery is **not supported**

The **runtime** half of #2190 — recovering which enum an enum value is **at run
time**, e.g. refining or inspecting an `Any`-boxed enum value — was previously
left open for a representation decision. The maintainer has now made that
decision, and it is **locked**:

> **Tier-1 enums resolve to a bare scalar integer discriminant with no heap
> object, no `ZapTypeDesc`, and are deliberately not `any_boxable`. The tier-1
> representation will NOT be changed to add a type tag/descriptor. Recovering a
> tier-1 enum's type (or variant) at run time is therefore unsupported by
> design.**

Rationale for the decision:

- The tier-1 scalar discriminant is the **hot path** for enums. Adding a
  per-value type tag or forcing boxing would make every tier-1 enum heavier for
  the sake of a niche capability (runtime type recovery of a value whose type is
  almost always statically known).
- The capability is **already available where it is cheap**: a **tier-3**
  (data-carrying) enum is a heap tagged struct that *already* carries a
  `ZapTypeDesc` in its object header, so it *is* `any_boxable` and an
  `Any`-boxed tier-3 enum can be type-tested at run time via the #1727
  descriptor compare — no new machinery.
- Where a tier-1 enum's type/variant genuinely matters at compile time, the
  **static** forms cover it: `isinstance(e, EnumType)` folds to a compile-time
  `bool` (above), `dir(e)` lists the variants (above), and a plain
  `e == Enum.Variant` answers the variant question for the scalar case.

This is **not** a "report a core gap and stop" case under the house rule: it is
a deliberate, recorded representation decision *not* to add a carrier, not a
workaround around a defect. No tier-1 representation change is made.

### How the unsupported path behaves (pinned)

Every surface that would try to recover a **tier-1** enum's type at run time is
rejected up front in sema with a clean, decision-documenting diagnostic — never
an ICE, never a silently-wrong answer. The message names the scalar-vs-reference
distinction, states it is *by design*, and points at the static form / a tier-3
enum:

| Surface | Example | Diagnostic |
| --- | --- | --- |
| Box into `Any` (call)  | `Any(c)`              | **ZAP4024** — `tier1_enum_box_msg` |
| Box into `Any` (cast)  | `c as Any`            | **ZAP4024** — `tier1_enum_box_msg` |
| Runtime `isinstance`   | `isinstance(c, t)` (a `Type` handle / value 2nd operand) | **ZAP4093** — `tier1_enum_runtime_msg` |
| `type()`               | `type(c)`             | **ZAP4093** — `tier1_enum_runtime_msg` |

The static `isinstance(c, EnumType)` *type-name* form is folded to a compile-time
`bool` (with the ZAP5142 advisory) **before** these surfaces are reached, so a
tier-1 enum is never left at a dead end for the common case. A tier-1 enum thus
**cannot enter `Any` at all**, which is what makes the runtime path closed and
sound: there is no `Any`-boxed tier-1 enum to mis-recover. `is_tier1_enum` is the
single classifier (`Ty::Named` with `!is_sum`) routing these messages.

Tests pinning this (host sema, no LLVM): `crates/sema/tests/introspection_1383.rs`
— `box_tier1_enum_into_any_via_call_is_rejected_by_design`,
`box_tier1_enum_into_any_via_as_cast_is_rejected_by_design`,
`runtime_isinstance_of_a_tier1_enum_is_rejected_by_design`,
`type_of_a_tier1_enum_value_is_rejected_by_design`,
`tier1_enum_runtime_diagnostics_point_at_the_static_form`, and the contrast
`tier3_enum_can_be_boxed_and_runtime_tested_unlike_tier1`.

### Split out: variant-level refinement syntax (#2212)

**Variant-level** refinement (`isinstance(c, Color.Green)`) is a **separate,
orthogonal** question and is **out of #1383 scope**: an enum variant is a
*value*, not a *type*, so it has no place in `isinstance`'s type position today,
and for a tier-1 enum the boolean form is already `c == Color.Green`. Designing a
variant-refinement surface (via `isinstance`, `match`/`case`, or neither) is
tracked independently as **#2212**. No variant syntax is designed or implemented
here.

### Status

With the tier-1 runtime scope decided and pinned, **#2190 is complete and
closed**. The static half (`dir(enumvalue)`, static `isinstance(enumvalue,
EnumType)`) shipped in PR #2205; this PR records the runtime-scope decision,
pins the unsupported-path diagnostics, and files the variant-syntax follow-up
(#2212).

<!-- Related: #1383 (introspection family) and its static-introspection ADR;
#2188 (dir members) / #2189 (static isinstance against an interface); the `Any`
epic #1724 and #1727 (runtime descriptor compare) / #1730 (Type handle); #2212
(variant-level refinement syntax, split out). -->
