---
title: The unit type None, and type arguments inferred from lambda bodies
status: Accepted
issue: 2071
pr:
date: 2026-12-15
domain: lang
supersedes:
superseded-by:
---

# The unit type `None`, and type arguments inferred from lambda bodies

**Status:** Accepted (maintainer choice: `T` may be unit)

## Decision

1. **`None` is a type**, the unit type. Its only value is `None`. `-> None` is
   the same as no return annotation, and `fn(...) -> None` is the same type as
   `fn(...)`. A local may be declared `None x = f()`, and `list[None]`,
   `dict[str, None]`, `Optional`-free fields etc. are allowed. A call to a
   function that returns nothing, used as a value, is `None` (so `print(f())`
   prints `None`, as in Python; it used to print `0`). `str(None value)`,
   `print`, f-strings and `repr` render `None`.
2. **A function-typed parameter binds a type parameter to `None`** when it is
   given a callable that returns nothing: with `def call[T](fn() -> T f) -> T`,
   `call(side)` (where `side` returns nothing) instantiates `T = None`. The
   `T = None` specialization returns nothing, so `return f()` in it is a bare
   return. One generic `submit` therefore accepts both kinds of task.
3. **Type parameters are inferred from a lambda body.** When a lambda is passed
   to a function-typed parameter of a generic function or method, the
   non-lambda arguments bind what they can first; the lambda's parameters are
   then typed from the parameter type, its body is checked with them in scope,
   and its type `fn(P…) -> R` (`R = None` for a body that returns nothing)
   binds the remaining type parameters. Lambdas are processed left to right.
   `call(lambda: square(n))` is `int64`; `apply(lambda x: str(x), 3)` binds
   `U = str` once `T = int64` is known.

The checker and the monomorphizer apply the same rules, so a result inferred
from a lambda is type-checked (`str s = call(lambda: 5)` is ZAP4001).

## Rationale

Zap has no variadic generic forwarding, so `Executor.submit` takes a closure
`fn() -> T`. Requiring an annotation on every `submit` result, or a second
method for tasks without a result, would diverge from Python's single
`submit`. Python spells the unit type `None`, so `-> None` and `Future[None]`
read as Python does.

A lambda's own type is formed only when its parameter types are known and its
body's type is known; a body whose type is not known never binds a type
parameter by guess, so inference fails closed with the existing "cannot infer
type argument" message. A body "returns nothing" only when it is a call to a
function, method or function value declared without a result, or `print`.

## Consequences

- The unit value is lowered as a one-value `i64`-sized scalar, so `list[None]`
  and fields of type `None` need no new runtime support.
- Built-in conversions whose result type does not depend on the argument
  (`str`, `repr`, `int`, `len`, `float`, `bool`, …) now have a known result
  type during monomorphization, which also lets `Optional.Some(len(xs) - 5)`
  infer.
- `x == None` on a `None`-typed value is still rejected as always-constant
  (ZAP4074).
