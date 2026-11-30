---
title: Enum-value introspection — dir(enumvalue) + static enum isinstance
status: Accepted
issue: 2190
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Enum-value introspection — `dir(enumvalue)` + static enum `isinstance`

**Status:** Accepted — records the enum-*value* slice of the #1383 introspection
family, a follow-up to the static-introspection ADR
(`decisions/lang/1383-static-introspection.md`), which deferred both pieces. It
ships the two parts decided entirely from a value's **known static enum type**
and documents the one part that is genuinely runtime — and genuinely blocked on
a representation decision — as a deferred follow-up.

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

## Deferred: runtime enum refinement (a representation decision)

The **runtime** half of #2190 — recovering which enum (and which variant) an
enum value is **at run time**, e.g. refining an `Any`-boxed enum value — is
**not** shipped and is **blocked on a representation decision for the
maintainer**:

- A **tier-3** enum is a heap tagged struct and already carries a `ZapTypeDesc`
  in its object header, so it *is* `any_boxable` and an `Any`-boxed tier-3 enum
  can already be type-tested at run time via the #1727 descriptor compare.
- A **tier-1** enum is a **bare scalar discriminant with no heap object and no
  descriptor**. It is deliberately `any_boxable == false`: there is **no carrier**
  for its enum type identity at run time. Recovering its enum type (let alone its
  variant) at run time would require **changing the tier-1 representation** —
  carrying a per-enum descriptor/tag on the value, or boxing it — which is
  exactly the kind of core-representation change the house rule says an
  introspection follow-up must **report, not force**.
- **Variant-level** refinement (`isinstance(c, Color.Green)`) additionally has
  **no surface syntax**: an enum variant is a value, not a type, so it cannot
  appear in `isinstance`'s type position today.

Per the golden rule, this ADR stops at reporting the gap. #2190 stays **open**
for the runtime half pending the maintainer's representation decision; the
static half above is complete.

<!-- Related: #1383 (introspection family) and its static-introspection ADR;
#2188 (dir members) / #2189 (static isinstance against an interface); the `Any`
epic #1724 and #1727 (runtime descriptor compare) / #1730 (Type handle). -->
