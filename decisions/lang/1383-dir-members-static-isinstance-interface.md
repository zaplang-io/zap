---
title: dir() members (methods + interface) and static isinstance against an interface
status: Accepted
issue: 1383
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# `dir()` members and static `isinstance` against an interface

**Status:** Accepted — the next static-only slice of the #1383 introspection
family, extending the pieces recorded in
`decisions/lang/1383-static-introspection.md`. Closes the two follow-ups
#2188 (`dir` listing methods / interface members) and #2189 (static-receiver
`isinstance(x, Iface)` against an interface). Still no new runtime machinery.

## Context

The first static-introspection slice (1383-static-introspection.md) shipped
`dir`, `issubclass`, and static-receiver `isinstance` against a *concrete*
target, and explicitly deferred two pieces:

- `dir` listed only **data members** — a struct's field names or an enum's
  variant names. Python's `dir()` also lists an object's **methods**.
- static `isinstance(x, T)` rejected an **interface** `T` (ZAP4093), because an
  interface target is a *conformance* question, not the descriptor-identity
  compare the concrete case folds.

Both are decidable entirely from a value's known static type, so — like the rest
of the slice — they need no `@reflect`, no `Any`, and no new runtime entry point.

## Decision

### `dir(T)` / `dir(structvalue)` now lists methods and interface members (#2188)

The result is still a freshly-allocated `list[str]` built from the statically
known member set, but the set is widened:

- **Struct type name / struct value** — data-field names **then** method names,
  each group in declaration order.
- **Enum type name** — variant names **then** method names, each in declaration
  order.
- **Interface type name** — its required-method names: its own (declaration
  order) **then** every method inherited from its transitive refined supertypes
  (D-0139), **de-duplicated** (a method a refining interface re-declares appears
  once, in its own slot).

Ordering is fixed and documented: **data members first, then methods, each in
declaration order** — matching the existing field-name behaviour. Only
**source-declared** members are listed; `@derive`-synthesized dunders are not
source members and do not appear.

An **enum value** and an **interface value** (as opposed to a type name) stay
rejected (ZAP4096): neither is recoverable from its erased ZIR type, a tracked
#1383 follow-up. Non-aggregate receivers remain ZAP4096.

The member lists are precomputed once per module in lowering
(`StructCtx::dir_members`, keyed by type name), from the AST (data members and
methods, in declaration order) and the already-folded interface dispatch tables
(whose own-then-supertype, de-duplicated order is exactly `dir`'s). `lower_dir`
only looks the list up — a struct value recovers its type name from its ZIR
struct id. Sema validates the subject kind; it no longer rejects an interface
type name.

### Static-receiver `isinstance(x, Iface)` folds conformance (#2189)

A statically-typed receiver tested against an **interface** target is no longer
ZAP4093. Whether the receiver's static type conforms to the interface is known
at compile time — structural conformance for a struct/tier-3 enum, the
refining-supertype closure for a refining interface (D-0016/D-0139) — so the
site folds to a constant `bool`, through the **same checker→lowering channel
`issubclass` uses**: the checker records the outcome in
`AnalysisFacts::const_bools` keyed on the `isinstance` callee span, and lowering
reads it back via `TypeMap::const_bool_at` and emits an `i1` constant. The
receiver expression is still evaluated for its side effects (matching the
concrete static-receiver path); the interface type name is not a runtime value
and is not evaluated.

Because the outcome is fixed, the site raises the non-fatal **ZAP5142**
"statically decidable" advisory (suppressible with `# noqa`), consistent with
the concrete static-receiver case.

Why fold in sema rather than in lowering: interface conformance lives only in
the checker (`conforms` / the refinement walk). Lowering builds itables **by
name** and has no signature-checked conformance oracle, so re-deriving the
answer there would be a second, divergence-prone implementation — exactly the
reasoning `issubclass` already records.

## Scope and boundaries

- **`Any` receiver + interface target** is a genuine **runtime** conformance
  query (does the boxed value's type conform?). That needs a runtime itable /
  conformance lookup that does not exist yet, so it stays rejected (ZAP4093)
  with a specific message and is a tracked **further follow-up** — this slice is
  the static-receiver fold only.
- The receiver must be a boxable concrete value (a struct or a tier-3,
  data-carrying enum). A receiver with no canonical descriptor (a tuple, a
  function value, a bare tier-1 enum) is rejected by the existing receiver check
  and is not folded on top.
- No new `Inst`, no new runtime entry point, no codegen surface — only
  LLVM-independent host logic plus the existing list / const-bool lowerings.

## Consequences

- `dir` now reflects a type's full source member surface, matching Python's
  "all accessible member names" intent for the shapes Zap supports statically.
- Static `isinstance` against an interface is a legal, folded test (not an
  error); a genuine runtime interface test still wants an `Any` receiver, which
  the ZAP5142 advisory nudges toward.
- The `const_bools` fold channel now has a second consumer (`isinstance`'s
  interface case) besides `issubclass` / `callable`, confirming it as the shared
  mechanism for compile-time boolean folds.

## Tracked follow-ups (still NOT done)

- **`Any`-receiver `isinstance(x, Iface)`** — runtime interface conformance;
  needs runtime itable support.
- **`dir` on an enum value / an interface value** — needs value→type recovery
  from the erased ZIR type.
- The remaining #1383 items recorded in `1383-static-introspection.md`
  (`getattr`/`setattr`/`hasattr` compile-time-constant-name fast path, `id(x)`).

<!-- Related: decisions/lang/1383-static-introspection.md (the first slice);
issues #2188, #2189; the `Any` epic #1724; interface refinement D-0139/#806. -->
