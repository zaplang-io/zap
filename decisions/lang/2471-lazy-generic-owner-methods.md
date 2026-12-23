---
title: Specialize generic struct and enum method bodies on demand
status: Accepted
issue: 2471
pr: 2583
date: 2026-12-23
domain: lang
supersedes:
superseded-by:
---

# Specialize generic struct and enum method bodies on demand

Constructing a generic struct or enum needs its concrete layout. A method on
that type may require operations such as equality on a type parameter. Those
operations matter when compiled code uses the method. For example, creating a
`Holder[P]` with a `dict[str, P]` field does not require `P.__eq__`. Calling a
method that compares the dictionaries does. This applies to structs (#2471)
and enums (#2581).

Monomorphization exposes concrete signatures for dispatch and specializes
direct calls on known generic instances using its function and method worklists.
Lowering can request more bodies for selected calls and overloads, function
addresses, and concrete interface table slots. Subsequent specialization
rounds include transitive dependencies of each requested body. Provisional
lowering passes can request more bodies before their diagnostics or ZIR are
returned. Ordinary source-level checking still applies to every method
declaration. Specialization and lowering diagnostics are reported only for
specialized bodies, including diagnostics that are independent of the concrete
type arguments. Reflection includes declared defaults on deferred signatures.

A chain of direct calls on known concrete receivers normally specializes in
one round. Interface slots, renderers, implicit protocols and operator
overloads can require another round. The review at `02d672a5` measured one
round for 427 of 433 passing golden programs and two rounds for the other six.
A host test checks that a chain of 41 direct calls needs just the initial
monomorphization worklist. Polymorphic recursion that keeps growing an instance
hits a located specialization limit (#2584). The guards bound type nesting,
mangled type components, and the number of lowering rounds independently.

Generator methods on generic owners retain the synthetic iterator type in the
checker’s generic method surface (#2582). A call requests the generator body
before lowering the iterator state, whose element type comes from the
specialized yields. Generator calls evaluate explicit arguments in source order
and fill omitted parameters before constructing the state (#2585). Generator
defaults use the same scope as other default expressions. Whether a default
can refer to an earlier parameter is decided for every call path in #2596.

Associated functions on generic owners use the same concrete signatures and
worklist. The caller can write owner arguments explicitly or infer them from
arguments or the declared destination (#2586). Collection ordering checks use
the instance's substituted `__cmp__` or `__lt__` signature (#2587). A
same-type `__cmp__` supplies the three-way result directly. When it is absent, a
same-type `__lt__` supplies strict order and lowering synthesizes a callback
for runtime operations that need a three-way result.
