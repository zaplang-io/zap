---
title: Fixed tuples support membership, truthiness, len, and homogeneous iteration
status: Accepted
issue: 2172
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Tuple builtin protocol: `in`, truthiness, `len`, and iteration

**Status:** Accepted

## Decision

A fixed (statically-sized, heterogeneous) tuple `(a, b, c)` now participates in
the builtin container/iteration protocol with CPython semantics:

- **`x in t`** is the disjunction of the per-field equalities `x == a | x == b |
  x == c`, compared in written order. Each comparison routes through the same
  `==` lowering, so elements use the usual equality semantics (numeric joins,
  `str`/`bytes` by contents, a struct's `__eq__`); the empty tuple is a constant
  `false`. `not in` negates it.
- **Truthiness** (`if t:`, `not t`, `t and …`, `t or …`) is `len(t) > 0` — a
  compile-time constant, since arity is static. `()` is falsy; every non-empty
  tuple is truthy.
- **`len(t)`** is the tuple's static arity, a compile-time constant.
- **Iteration** (`for x in t`, comprehensions, and every consumer that iterates
  through the shared D-0048 protocol — `sum`, `list(...)`, `set(...)`,
  `sorted(...)`, `iter(...)`, a `*t` splat, `dict(pairs)`) visits the fields in
  order **when the tuple is homogeneous**: every element shares one type `T`, so
  the loop variable has the single static type `T`. The empty tuple iterates
  zero times.

A **mixed-type** tuple (elements that do not all share one type, e.g.
`(1, "a")` or `(1, 2.0)`) is deliberately **not iterable**: in a statically-typed
language there is no single element type to bind the loop variable to. This is a
clean `ZAP4070` error with a tuple-specific message pointing at indexing
(`t[0]`, `t[1]`, …) or building a list — never an ICE. Membership, truthiness,
and `len` work on any tuple regardless of homogeneity.

## Rationale

Sema already accepted tuple-as-container and tuple-as-iterable, but AST→ZIR
lowering had no tuple arm for these operations: a tuple's interned struct id sits
past `ctx.names`, so the generic struct-dunder paths (`__contains__`, `__bool__`,
`__len__`) and the D-0048 iterator protocol (`setup_iter`/`next_form`) indexed
`ctx.names[sid]` out of bounds and **panicked the compiler** (#2172). Tuples
already supported indexing (`t[0]`), so this was a per-operation hole in the
tuple protocol, not a missing type. A crash is never acceptable regardless of the
eventual semantics, so the floor was to turn each ICE into either working support
or a clean sema error.

Membership, truthiness, and `len` are unambiguous for any tuple (a static unroll
or a compile-time constant), so they are implemented directly. Iteration is the
one genuine design question: CPython iterates any tuple dynamically, but Zap's
loop variable needs a single static type. Requiring homogeneity (every field the
same type) is the choice that keeps sema and lowering trivially in agreement — no
numeric-join divergence between the two layers — handles the overwhelmingly
common case (`for x in (1, 2, 3)`), and gives a precise, actionable error for the
rest. Yielding a joined/numeric-widened type was rejected because the join would
have to be recomputed identically in lowering (which, on the host `lower_module`
path, has no sema types to consult), inviting a sema-accepts / lowering-rejects
mismatch. Yielding `Any` for a heterogeneous tuple (now that `Any` exists, #1728)
was rejected as a much larger semantic commitment the issue did not ask for; it
remains a possible future enhancement.

Iteration is implemented by **materializing the tuple's fields into a fresh
`list[T]`** and reusing the proven list-iteration machinery
(`break`/`continue`/`else`, tuple-unpacking targets, generator-safe hoisting) —
exactly as `set`/`heap`/`deque` iteration already snapshots into a list. This
adds no new ZIR `Inst` variant (so no `inst_dest` GC-rooting obligation): it reads
each field with the existing `FieldGet` and pushes with the existing
`zap_list_push_*`.

## Consequences

- The three ICEs (`in`, truthiness, `len`) become working CPython-semantics
  support; the fourth case (iteration) becomes working support for homogeneous
  tuples and a clean, tuple-specific `ZAP4070` for mixed-type tuples.
- Enabling tuples in the shared `iterable_elem`/`iter_result_ty` predicates means
  every consumer reached through the D-0048 protocol now accepts a homogeneous
  tuple: `for`, comprehensions, `sum`, `list(...)`, `set(...)`/`set[T](...)`,
  `oset[T](...)`, `sorted(...)`, `iter(...)`, `*t` splat, and `dict(pairs)`.
  `sum`/`iter`/`sorted` bypassed the shared iteration chokepoint and were updated
  to materialize a tuple to a list first (they previously ICE'd or clean-errored
  on a tuple).
- Builtins that still require a `list` specifically and reject a tuple with their
  own pre-existing arg check (`min`/`max`/`any`/`all`/`reversed`/`map`/`filter`,
  and `tuple(iterable)`) are unchanged: they stay cleanly rejected (no ICE, no
  sema/lowering divergence). Extending them to accept tuples is a separate,
  out-of-scope enhancement.
- Iteration materializes a backing list (one allocation), so it is not
  allocation-free like CPython's; this matches the existing `set`/`heap`/`deque`
  iteration model and is semantically transparent.

<!-- Related: decisions/lang/1169-mono-consumes-sema-types.md (sema→lowering type
bridge), the D-0049 tuple equality path reused by nested membership. -->
