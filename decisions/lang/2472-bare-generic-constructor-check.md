---
title: A bare generic constructor is checked against its declared instance
status: Accepted
issue: 2472
pr:
date: 2026-12-23
domain: lang
supersedes:
superseded-by:
---

# A bare generic constructor is checked against its declared instance

**Status:** Accepted. Completes #2472 on top of
`decisions/lang/2476-generic-instance-type-arguments.md`.

## Context

#2476 made sema carry the type arguments of a generic struct instance
(`Box[int64]` is `Named("Box", [Int64])`), which already rejects every program
in the #2472 report: a mismatched method argument, `Box[str] b =
Box[int64](...)`, mismatched instances as arguments, returns, fields, collection
elements, nested instances and type aliases.

It deliberately left a **bare** constructor `Box(v=...)` argument-less, so its
type is a wildcard: lowering takes the type arguments from the declared type it
flows into (#2467). The consequence was that `Box[int64] b = Box(v="s")` passed
sema and was rejected only by lowering, after monomorphization. Front-end-only
consumers (the language server, `zapc_analysis`) missed it, and inside a list
display (`list[Box[int64]] xs = [Box(v="s")]`) lowering reported it with no
source location.

## Decision

Where a bare constructor of a generic struct meets a declared concrete
instance of the same struct, sema checks its field arguments against the
instance's substituted field types, with the same check and diagnostic as an
explicit `Box[int64](v=...)` (`ZAP4021` at the argument).

- **Hook.** The check runs from `check_no_collection_reinterpret`, the hook
  every position with a declared type already calls once the value is
  coercible: a typed binding, a reassignment, a return, a call or method
  argument (positional or keyword), a struct or explicit-instance constructor
  field, and a field store.
- **Looks through** an `Optional` target, the elements of a list / set / dict /
  tuple display (each against its declared element type), and both branches of
  a conditional expression. A nested bare constructor (`Box(v=Box(v=...))`) is
  checked field by field, recursively.
- **No inference from arguments.** The constructor's own type stays
  argument-less. It is checked against the declared type, with `coercible`, so
  every widening lowering accepts stays accepted: an untyped literal, `int64`
  into `float64`, `None` or a payload into an `Optional`, `[]` into a
  `list[int64]`. Inferring the arguments from the field values instead (the
  option #2476 rejected) would reject `Box[float64] b = Box(v=i)` for an
  `int64` `i`.
- **Wildcard targets unchanged.** An `auto` binding, a bare `Box` annotation and
  a target whose arguments are an erased type variable are not checked.
- **One error per site.** The arguments are re-inferred silently, so an
  argument's own error is not reported twice; a whole-value mismatch
  (`Box[int64] b = Pair(...)`) is still reported once, by the caller.

Python reference: `mypy` and `pyright` infer `Box(...)` from the expected type
(bidirectional inference), so `b: Box[int] = Box("s")` is an argument error.

## Consequences

- No program lowering accepted is newly rejected: lowering already rejected
  every program this check rejects. The difference is that sema reports it, at
  the argument.
- Positions with no declared type in sema are out of scope here and keep their
  lowering diagnostics: `list.append` and an indexed store (`d[k] = ...`) do not
  check the element type in sema for any element type, and a parameter default
  value is not checked in sema. Those are general sema gaps, tracked
  separately.
