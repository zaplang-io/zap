---
title: Ordering key= takes lambdas, single-argument builtins and str methods
status: Accepted
issue: 2491
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# Ordering `key=` takes lambdas, single-argument builtins and `str` methods

**Status:** Accepted.

## Decision

The `key=` of `sorted()`, `list.sort()`, `min()` and `max()`, and the function
argument of `map()` / `filter()`, accept:

| Form | Meaning | Typed as |
|---|---|---|
| `lambda v: expr` | as in Python | `v` is the element type; the result is `expr`'s type |
| `len`, `abs`, `str`, `int`, `float`, `ord` | the builtin applied to one element | `builtin(element)` |
| `str.lower` (any `str` method) | `lambda v: v.lower()` | the method's result |
| a `def` / function value | as before | its signature |
| `None` (`key=` only) | no key | the element itself must be orderable |

A builtin name shadowed by a local is the local. A wrong shape (a lambda of
the wrong arity, a non-function, a function that does not accept the element
type) and a non-orderable key result are located `ZAP4024` errors.

## Rationale

These are the most common Python keys, and a builtin is not a first-class
function value in Zap. Rather than make every builtin first-class (a much
larger change to their overloaded signatures), the position that takes the
function knows the argument type, so it types and lowers the builtin as a
one-argument lambda over the element (the mechanism the heap helpers already
used for `heap.nlargest(key=len)`).

## Consequences

- `map(str, xs)` and `filter(lambda v: ..., xs)` work for the same reason.
- Multi-argument builtins (`max` as a key, `pow`) and other builtins are not
  accepted as function values; a `lambda` wrapping them is the spelling.
- A key that returns a tuple type-checks, but a tuple returned by a function
  is not yet copied when stored, so tuple keys do not order correctly until
  #2508 is fixed (it affects any tuple call result stored in a collection).
