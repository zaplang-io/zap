---
title: Sema carries the type arguments of a generic struct or enum instance
status: Accepted
issue: 2476
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# Sema carries the type arguments of a generic struct or enum instance

**Status:** Accepted. The check-time half of #2467
(`decisions/lang/2467-representation-preserving-coercion.md`).

## Decision

`Ty::Named` carries type arguments: `Box[int64]` is `Named("Box", [Int64])`.
The variant was widened (`Named(String)` to `Named(String, Vec<Ty>)`) rather
than adding a variant beside it, so the compiler located every one of the ~340
match and construction sites. Every existing site ignores the arguments and
keeps its meaning.

- **Resolution.** A generic user struct or enum written with arguments resolves
  with them (`resolve_type`, and `resolve_type_scoped` keeps a type variable
  in an argument). A non-generic type, a bare generic name, an erased receiver
  (`self` inside the type's own methods) and the compiler-known nominal types
  carry no arguments.
- **Use sites.** A generic struct or enum records its un-erased surface: field
  and method signatures with its parameters kept as type variables. On an
  instance, a field read, a method's parameters and its result are substituted
  with the instance's arguments. `Box[int64].get() -> T` is `int64`, and
  `b.put("x")` is ZAP4021. An explicit-argument constructor `Box[int64](v=...)`
  is typed as the instance and checks each field argument (ZAP4021).
- **Identity.** Instances are invariant in their arguments, like an `Optional`
  payload: `Box[int64]` is not a `Box[str]` or a `Box[int32]`. An
  argument-less side and an `Unknown` argument are wildcards. An untyped
  literal leaf adopts its concrete counterpart, as in
  `optional_payload_assignable`.
- **Field stores.** A store `recv.f = value` into a user struct's data field is
  checked against the field's type, substituted for an instance (ZAP4001). The
  scan for #2476 found that sema never type-checked field stores at all. Only
  lowering caught a representation change, and a pointer-to-pointer mismatch
  was invisible. The check covers a named receiver (`b.v = ...`,
  `self.v = ...`). A computed receiver keeps the loose handling.
- **Display.** Diagnostics print the arguments: `Box[int64]`.
- **Monomorphization unchanged.** `Ty::to_ast_type` still bridges the bare name.
  The arguments are front-end typing only, so mono and lowering see exactly
  what they saw before.

A bare constructor `Box(v=1)` stays argument-less (a wildcard). Its type
arguments come from the annotation it flows into (#2467 lowering). Inferring
them from the field arguments would reject `Box[float64] b = Box(v=x)` for an
`int64` `x`, which lowering accepts.

## Rationale

Before #2476, sema typed a generic instance through its erased parameter
(`Unknown`). Mismatches were caught only by lowering, one at a time, with no
editor or LSP diagnostic, and two instances were the same type to sema. Python
type checkers (`mypy`, `pyright`) type `Box[int].get()` as `int`.

## Consequences

- Sema reports the #2467 programs itself, at the use site and in source
  spelling. Lowering's representation backstop stays as defense in depth.
- Payload compatibility for `channel[T]` and `ContextVar[T]` gained the same
  invariant-with-wildcard rule. A `ContextVar[Unknown]` from an erased generic
  builds a `ContextVar[Cell[T]]` field.
- The lazy `==` of the collections mappings (#1753) treats two instances with
  compatible arguments as the same type. An `auto` binding from a literal can
  carry an untyped argument (`ChainMap[str, int]`).
- The #1337 test that pinned a generic field read as fail-closed now pins the
  typed read, plus the argument-less fail-closed case.
