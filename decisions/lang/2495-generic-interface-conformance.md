---
title: Generic interface conformance substitutes instance and supertype arguments
status: Accepted
issue: 2495
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# Generic interface conformance substitutes instance and supertype arguments

**Status:** Accepted.

## Decision

Sema checks conformance to a generic interface instantiation with every type
argument substituted:

1. A generic struct **instance** conforms with its own arguments substituted
   into its methods: `Box[str]`'s `def get(self) -> T` is `-> str`, so
   `Source[str] a = Box[str]("x")` is accepted and `Source[int64]` rejected.
2. A generic **supertype's** arguments flow down the refinement chain:
   `interface Bag[E]: Source[E]` makes `Bag[int64]` require `Source[int64]`'s
   methods (arguments may be permuted: `Swapped[X, Y]: Pair[Y, X]`).
3. A generic function binds its type parameters from an interface
   instantiation parameter: `def feed[E](Sink[E] s, E v)` called with a
   `Sink[int64]` binds `E := int64`, and a conflicting `v` is a located
   `ZAP4021`.

Generic interface instantiations are invariant in their arguments, with an
erased argument a wildcard, like generic struct instances (#2476).

## Rationale

Lowering already dispatched these correctly (#2484: one itable per
instantiation); sema rejected the valid programs because conformance read the
raw generic method signature and ignored supertype arguments, and inference
did not descend into `Iface[...]`. These match Python's `Protocol[T]`
semantics under a static checker.

## Consequences

- An interface refining a generic supertype records the supertype's argument
  types; a non-generic supertype is unchanged.
