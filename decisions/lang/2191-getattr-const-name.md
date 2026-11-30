---
title: Typed getattr/setattr/hasattr by a compile-time-constant name
status: Accepted
issue: 2191
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Typed `getattr` / `setattr` / `hasattr` by a compile-time-constant name

**Status:** Accepted — the typed, zero-cost half of the attribute-access family
in the #1383 introspection epic. It complements, and does not change, the
dynamic runtime-name accessors shipped in #1731 (ADR
`decisions/lang/1724-any-type.md` point 10). Resolves the surface questions
raised in RFC Discussion #2194.

## Context

#1731 shipped `getattr`/`setattr`/`hasattr` as **runtime-name** attribute
access over an `@reflect`-annotated struct: the attribute name is a runtime
`str`, the field table is walked at run time, the result/stored value is the
universal `Any`, and a missing field raises a catchable `AttributeError`. That
is the right model when the name is genuinely dynamic, but it is strictly more
machinery than a program needs when the name is written as a literal
(`getattr(p, "x")`) — the field, its offset, and its type are all known at
compile time. Overloading the same three builtins to take a precise, typed path
in that case gives Python-shaped introspection code zero-cost semantics without
an `@reflect` opt-in and without boxing through `Any`.

## Decision

When the attribute name is a **compile-time-constant string literal** AND the
receiver is a **plain (non-`@reflect`) struct**, the three accessors take a
typed field-access path. Everything else is unchanged.

1. **Overload the existing builtins — no new spelling.** The typed path fires
   only on (constant-literal name ∧ non-`@reflect` struct receiver). Resolution
   is entirely at compile time, so the overload is unambiguous: an `@reflect`
   struct / `Any` receiver, or a runtime (non-literal) name, keeps the dynamic
   path (#1731) exactly as before. A *raw* string literal (`r"x"`) is still a
   constant `str` and qualifies; a byte string (`b"x"`) and an f-string (a
   runtime interpolation) do not.

2. **`getattr(p, "f")` is exactly `p.f`**, typed as the field's real static
   type. It does **not** widen to `Any`. It lowers to the same `FieldGet` (with
   the same located `NullReferenceError` guard and `--race` instrumentation) the
   literal-name field read emits — no name compares, no box, no runtime miss
   path.

3. **`setattr(p, "f", v)` is exactly `p.f = v`**, a plain field store subject to
   the ordinary store rule (the value must be coercible to the field's type,
   ZAP4001 otherwise). It takes a **bare** value, not an `Any` box (the dynamic
   form requires `Any(v)`). It lowers to the same `FieldSet` the literal-name
   assignment emits — no checked `Any` unbox, no name compares, no miss path.

4. **`hasattr(p, "f")` folds to a compile-time `bool`** through the
   `AnalysisFacts::const_bools` → `TypeMap::const_bool_at` channel, exactly like
   `issubclass`/`callable`: `True` iff `f` is a declared **data field**, else
   `False`. The receiver is not evaluated (as for `issubclass`/`callable`). A
   missing name or a method name folds to `False` — never an error (`hasattr`
   is a presence test).

5. **Missing constant field name is a compile-time error (ZAP4097)** for
   `getattr`/`setattr` — not a runtime `AttributeError`. Because the name is a
   constant, an unknown field is a typo, caught early. (`hasattr` folds `False`,
   per point 4.)

6. **Receiver scope.** With a constant name:
   - **plain `struct`** → all three accessors.
   - **`value struct`** → `getattr` + `hasattr` only. **`setattr` on a
     `value struct` is a compile-time error (ZAP4097)**: a value struct is
     copied when passed, so a reflective store would mutate a throwaway copy —
     the diagnostic points at direct field assignment (`p.f = v`) instead.
   - **enum, scalars** (`int*`/`float*`/`bool`/`str`/`bytes`/`char`),
     **collections** (`list`/`dict`/`set`/`tuple`/`deque`/`heap`/`oset`/`array`),
     **`Optional`**, **interface values**, **function values**, **`Type`
     handles** → a constant name is a compile-time error (ZAP4097): they carry
     no named data fields.
   - **`Any` / `@reflect` types** → the dynamic runtime path (#1731), unchanged.

7. **Methods are not accessible via these builtins in v1 (ZAP4097).**
   `getattr(p, "some_method")` / `setattr(p, "some_method", _)` are compile-time
   errors, and `hasattr(p, "some_method")` folds to `False`. Returning a bound
   method needs first-class bound-method values, which Zap does not have yet.
   This is deferred (it intentionally blocks monkey-patching for now); revisit
   once bound-method values exist.

## Rationale

- **Overload, not a new builtin.** Python programmers already reach for
  `getattr(obj, "field")`; a second spelling would be surprising. The dispatch
  is a pure compile-time predicate, so there is no runtime ambiguity to resolve.
- **Typed, not `Any`.** A constant name means the field type is known, so paying
  the `Any` box/descriptor round-trip (and the explicit `as T` unbox at the use
  site) would be gratuitous. The typed form is byte-identical to `p.f`.
- **`value struct` `setattr` rejected.** A reference struct's `setattr` mutates
  the shared instance; a value struct's would mutate a copy that is discarded on
  return — silently a no-op. Rejecting it (rather than quietly storing into a
  temporary) matches how `@reflect` itself refuses a `value struct` (#1731).
- **Methods deferred.** Without bound-method values there is nothing coherent for
  `getattr` to return for a method, so v1 exposes data fields only and keeps the
  surface honest.

## Alternatives considered

- **A distinct typed spelling** (e.g. a separate builtin or a `.` operator
  sugar): rejected — it fragments the surface for no semantic gain, since the
  compile-time dispatch is unambiguous.
- **Widening the typed `getattr` to `Any` for uniformity with #1731:** rejected
  — it discards the static type the constant name makes available and forces a
  needless unbox.
- **Folding a missing-field `getattr` to a runtime `AttributeError`** (as the
  dynamic path does): rejected — a constant name cannot miss at run time unless
  it is a typo, which is exactly what a compile-time error should catch.

## Consequences

- The three builtins now have two compile-time-disjoint behaviours; sema's
  `classify_typed_attr_recv` and lowering's `typed_attr_sid` apply the same
  predicate, so the two layers always agree on which path a call takes.
- No new ZIR `Inst` and no new runtime entry point: the typed path reuses the
  existing field load/store lowering, and `hasattr` reuses the existing
  `const_bool` fold channel.
- `delattr` remains unsupported (fixed layouts, #1731); a runtime-name accessor
  on a non-`@reflect` struct remains ZAP4095.

## Tests

- Sema (`crates/sema/tests/typed_attr_2191.rs`): the typed result type, the
  `value struct` `setattr` rejection, missing-field / method-name errors, the
  non-struct receiver errors, the `setattr` type-mismatch, and the unchanged
  dynamic `@reflect` / runtime-name path (regression).
- Lowering (`crates/ir/tests/typed_attr_2191.rs`): the typed accessors emit a
  bare `FieldGet`/`FieldSet` with none of the dynamic dispatch (name compares,
  boxing, checked unbox, miss raise), the `hasattr` fold emits no dispatch, and
  the dynamic path still emits the full machinery.
- Goldens (`tests/golden/typed_attr_2191_{get,set,hasattr}.zap`): the typed
  read, the typed store with read-back, and the `hasattr` `True`/`False` fold,
  end-to-end on CI.
