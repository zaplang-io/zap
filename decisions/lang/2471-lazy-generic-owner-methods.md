---
title: Specialize generic struct and enum method bodies on demand
status: Accepted
issue: 2471
pr:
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
declaration.

Generator methods on generic owners retain the synthetic iterator type in the
checker’s generic method surface (#2582). A call requests the generator body
before lowering the iterator state, whose element type comes from the
specialized yields.
