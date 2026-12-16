---
title: Interface method calls type-check their arguments
status: Accepted
issue: 2479
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# Interface method calls type-check their arguments

**Status:** Accepted. Completes #1653 (struct) and #1642 (enum) for interfaces.

## Decision

A method call through an interface value or a bounded type parameter checks
its arguments against the interface method's signature. The interface's type
parameters are substituted by the bound's (or the parametrized value's)
arguments (`subst_iface_sig`).

- A positional argument must be coercible to its parameter (ZAP4021), and a
  keyword to its named parameter (ZAP4022). Keyword-only stays enforced
  (#2469). Arity stays loose, as on the other receiver paths.
- Any interface type variable left unbound is a wildcard: the parameter of a
  bare generic interface, an associated type, or its `T.Out` projection.
- A value of a bounded type parameter satisfies a parameter typed by its bound
  (or a supertype of it), which is how `Self` is spelled for an interface.
- Every receiver form is covered: a name, a parametrized interface value
  (`Sink[int64] s`), a field, a call result. Before #2479 only a bare name was
  resolved against the interface. Any other receiver form was untyped, and its
  unknown methods were not even ZAP4080.

- Lowering binds the same way. A dynamically dispatched call assembles its
  arguments with the method's parameter names and defaults (`plan_call_args`),
  like a direct method call. Before, it passed the written arguments
  positionally: `s.sh(1, b="B", a="A")` swapped `a` and `b` at run time, and an
  omitted defaulted parameter produced an invalid LLVM module.

## Rationale

Sema only inferred these arguments, so `s.sh("x")` for `def sh(self, int64 n)`
was accepted. A pointer-to-pointer mismatch (`str` for a `list[int64]`) was
invisible to every stage.

## Consequences

Calling a method typed by a generic interface's own parameter through a
parametrized interface value is still erased in lowering (one itable per
interface). That is #2484.
