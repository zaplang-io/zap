---
title: `range` is an ordinary name, not a reserved keyword
status: Locked
issue: 2525
pr:
date: 2026-12-22
domain: lang
supersedes:
superseded-by:
---

# `range` is not reserved

**Status:** Locked

## Context

#2525 was widened after an audit of every hard keyword. `range` had the same
shape as `close` (decisions/lang/2525-close-is-not-reserved.md): it never had
a statement form or any meaning a plain name could not carry.

- `range(n)` / `range(a, b, step)` is a built-in call. The parser already read
  the `range` keyword back as `Expr::Name("range")` in value position, and
  sema and lowering dispatch on that name.
- `range` in type position (`range r = range(3)`) was a keyword type whose
  spelling sema resolves by name (`"range" => Ty::Range`).
- The `@range(lo, hi)` field decorator (D-0036 / D-0101) needed a special case
  in `decorator_name` because the word was reserved.

What the reservation still did was reject `range` in every declaration slot:
a method `def range(self)`, a field `int64 range`, a parameter, a keyword-argument
label `f(range=(0, 1))`, a pattern label and an import alias. Python code
uses those spellings (`numpy.histogram(a, bins, range=(lo, hi))`, the S3
`GetObject` `Range` member), and the AWS code generator escapes them as `range_`.

## Decision

1. The lexer no longer reserves `range`; it is an IDENT. The `Keyword::Range`
   variant, its `is_type()` membership, the value-position special case in
   `parse_atom` and the `decorator_name` special case are removed.
2. Every existing program parses to the same AST. `range(...)` is still
   `Expr::Name("range")`, and a `range` type annotation is still the type name
   `"range"`, now reached through the identifier branch of `parse_type`. Sema,
   lowering and codegen are unchanged.
3. `range` can be used as a method, interface method, enum method or variant,
   field, parameter, keyword-argument label, class-pattern label, import path
   segment or alias, local, loop target, lambda or comprehension variable.
4. No stdlib API used a `range_` spelling, so there is nothing to alias.

## Consequences

- An unqualified call `range(...)` always reaches the built-in, also where a
  local or top-level function named `range` is in scope. This is the existing
  rule for every built-in name (`len`, `open`, `close`), tracked in #2458.
  The close ADR says a user free function named `close` shadows the built-in;
  today the built-in call wins instead, as for `len`. #2458 tracks the fix.
- Removing a reserved word is strictly widening. The remaining type keywords
  (`channel`, `list`, `set`, `bytes`, ...) stay reserved because they are used
  in type position; accepting them in declaration slots is #2544.

## Amendment (2026-12-23, #2458)

The first Consequences item ("An unqualified call `range(...)` always reaches
the built-in, also where a local or top-level function named `range` is in
scope") is superseded by
[2458-program-names-shadow-builtins](2458-program-names-shadow-builtins.md):
a local or a program-level `range` (function, variable or type) now shadows
the built-in, as in Python. The decision above is otherwise unchanged.
