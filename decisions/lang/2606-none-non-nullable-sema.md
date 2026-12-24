---
title: Sema rejects None for a non-nullable type and member access on an unwrapped Optional
status: Accepted
issue: 2606
pr:
date: 2026-12-24
domain: lang
supersedes:
superseded-by:
---

# Sema rejects `None` for a non-nullable type and member access on an unwrapped `Optional`

**Status:** Accepted. Follows from D-0014 (only reference types are nullable),
D-0065 (`Optional[T]`), and the #1489 ADR
([1489-null-reference-error.md](1489-null-reference-error.md)), which made
`Optional[T]` the type the compiler forces you to unwrap. No new language rule:
both errors were already rejected. They used to be caught only in lowering, as
an unlocated `ZAP6001`.

## Decision

1. **ZAP4101: a bare `None` where the expected type cannot hold it.** The
   non-nullable types are the ones lowering already rejects (`lower_none_expr`):
   a scalar (`int*`, `uint*`, `usize`, `float*`, `bool`, `char`), a
   named-constant (tier-1) enum, and a `value struct`. Sema reports the error at
   the `None`, names the Zap type, and suggests `Optional[T]`:

   ```
   t.zap:4:18: error[ZAP4101]: `int64` cannot be None (a scalar is not nullable, D-0014); declare it `Optional[int64]` to allow None
   ```

   Every typed position is covered:

   | Position | Where sema checks it |
   |---|---|
   | positional, keyword and variadic arguments of functions, struct and enum methods, generic calls; constructor fields; list / dict / set mutator arguments | the shared typed-value check `check_no_collection_reinterpret`, which every typed position already reaches once its value is known to convert |
   | local and module bindings, reassignment, chained assignment, `return`, field store, index store | the same check (through `check_collection_literal_elems`) |
   | interface method arguments | `check_iface_method_args` |
   | enum variant payloads (`Shape.Circle(None)`, `Shape.Circle(r=None)`, `Box[bool].Full(None)`, `Optional[int64].Some(None)`) | `check_variant_construction`; explicit type arguments give a type-parameter payload its concrete type |
   | parameter defaults (`def f(int64 n = None)`), field defaults (`int64 n = None`) | `check_function`, `check_field_none_defaults` |

   The value is walked the way lowering builds it: a `None` literal directly,
   both branches of a conditional expression, each element of a list / set /
   dict / tuple display against its element or field type (also through an
   `Optional` payload: `Optional[list[int64]] xs = [1, None]`), and the payload
   of `Optional.Some(...)` against an expected `Optional[T]`. A value checked
   twice (each target of `a = b = None`) is reported once.

2. **ZAP4102: a field read, field store or method call on an `Optional[T]` that
   was not unwrapped.** Reported at the member name:

   ```
   t.zap:4:14: error[ZAP4102]: value of type 'Optional[P]' has no attribute 'name'; unwrap it first (`match`, `.unwrap()`, or narrow with `if x is not None:`) to reach 'name' on 'P'
   ```

   The `Optional` enum's own methods (`is_some`, `is_none`, `unwrap`,
   `unwrap_or`, ...) and the capability dunders stay callable. A narrowed
   binding (`if p is not None:` or an early `return` on `p is None`, #2175) has
   the payload type, so `p.name` keeps compiling there, as does a `match` binding.

## Rationale

- **Sema, not lowering.** Lowering has no source span for these sites and prints
  IR type names (`i64`, `i1`). Sema has both. The lowering checks stay as a
  defensive backstop.
- **Reject exactly what lowering rejects.** The non-nullable set mirrors
  `lower_none_expr` and nothing more, so no program that compiled before stops
  compiling. A tier-3 (payload) enum and a tuple are left alone here: both are
  pointer-represented, and whether they should accept `None` is a separate
  question from where the existing check runs.
- **One hook for most positions.** A `None` literal infers `Unknown`, which
  `coercible` accepts everywhere, so the check cannot live in `coercible`
  (which sees types, not expressions). `check_no_collection_reinterpret` is
  already called with the value expression and expected type at every typed
  position, right after its `coercible` check. Calling the `None` check there
  covers those positions without touching each call site. The few positions that
  do not reach it (interface method arguments, variant payloads, defaults)
  call the check directly.
- **Two new codes** instead of reusing the site codes (ZAP4001 / ZAP4021 /
  ZAP4003 / ZAP4064): the error is the same at every site, and one code with
  one explanation (`zap explain ZAP4101`) teaches the D-0014 rule wherever it
  comes up. ZAP4102 likewise names the "unwrap first" fix.

## Consequences

- Passing `None` to a non-`Optional` **reference** type (`str`, a collection, a
  plain `struct`, an interface) is unchanged: accepted (D-0014, #2562) and a
  dereference raises `NullReferenceError` (#1489).
- **Still on the backstop:** a generic call whose type parameter is fixed only
  by the surrounding context, not by any argument (`int64 n = id(None)` with
  `def id[T](T x) -> T`). Sema has no type for `T` there, so lowering reports
  it as before. Sema does not type-check parameter and field defaults in
  general (only the `None` case here); a mistyped non-`None` default is still
  a lowering error.
- Tests: `crates/sema/tests/none_non_nullable_2606.rs` (every position above,
  with code and span, plus positive guards for `Optional`, reference types,
  nested `Optional`, narrowing and `match`).
