---
title: `Any` is not a hashable key — heterogeneous hashed keys go through `Hashable`
status: Accepted
issue: 2159
pr:
date: 2026-12-03
domain: lang
supersedes:
superseded-by:
---

# `Any` is not a hashable key

**Status:** Accepted. Resolves #2159 (a deferred follow-up listed "out of v1" on
the `Any` epic, ADR `decisions/lang/1724-any-type.md`) and amends that ADR's
consequences. The maintainer directed this decision; it is recorded here as the
normative amendment.

## Context

ADR 1724 added `Any` (a `{descriptor, data}` type-erased value) and `#1728`
rejected `Any` in a hashed/ordered **key** position with `ZAP4094` (`set[Any]`,
`dict[Any, _]`, `heap[Any]`, `oset[Any]`, and a key tuple holding `Any`), noting
an `Any` key would need hash/eq-through-descriptor dispatch and deferring it to
this follow-up. #2159 proposed lifting the rejection, with equality defined as
**same descriptor identity AND payloads equal by that type's `==`** and hashing
dispatched through the descriptor.

Two independent facts sink that proposal:

1. **It contradicts a locked language rule.** `decisions/lang/2179-cross-type-equality.md`
   (Locked, CPython parity) makes `==` total and compares numerics **by value
   across kinds**: `1 == 1.0`, `1 == True`, `2 == 2.0` are all `True`. But
   `int` and `float` have distinct type descriptors, so descriptor-identity
   equality makes `Any(1)` and `Any(1.0)` **different keys**. A container in
   which `a == b` holds yet `a` and `b` are distinct keys violates the one
   invariant every hash table must keep (equal keys collide) — a silent
   correctness fork, not a corner case. Honoring #2179 instead would require
   importing CPython's cross-kind numeric-hash normalization
   (`hash(1) == hash(1.0) == hash(True)`), which is real spec + runtime surface,
   not an implementation detail.

2. **`Any`-restricted-to-hashable does not compose.** Any usable form of `Any`
   keys must restrict them to hashable payloads, and that restriction can only be
   enforced by the compiler's built-in knowledge of `set`/`dict`. A user-defined
   container written in Zap (`struct MyDict[K, V]`) has no such special case, so
   `Any` keys either slip into it unchecked and break at runtime when a
   non-hashable payload arrives, or the stdlib containers accept a key form the
   ecosystem's own containers cannot — an inconsistency baked into the language.

The language already has the composable primitive for "a heterogeneous set of
things known to be hashable": the `Hashable` interface (⊃ `Equatable`). A user
writes `struct MyDict[K: Hashable, V]` and gets the **identical compile-time
guarantee** the built-in containers have, uniformly, through ordinary generics —
the "generics first, `Any` is the escape hatch, never the default" philosophy of
ADR 1724 applied exactly. `Any` keys fail that test; `Hashable` keys pass it.

## Decision

1. **`Any` will not become a hashable/ordered collection key.** `ZAP4094`
   (#1728) stays: `set[Any]`, `dict[Any, _]`, `heap[Any]`, `oset[Any]`, and a
   key tuple holding `Any` remain a compile error. This is now a settled
   rejection, no longer a deferred follow-up. #2159 is closed as rejected.

2. **The vehicle for a heterogeneous hashed key is `Hashable`, not `Any`.** A
   bounded type parameter `[K: Hashable]` already works for monomorphized
   generic containers. Whether to additionally admit the *existential* element
   form — `set[Hashable]` / `dict[Hashable, _]`, which today is rejected by the
   deliberate "keys stay exact: an interface value is unhashable" stance in
   `crates/sema/src/lib.rs` — is a separate feature decision tracked on its own
   issue, out of scope here. If pursued, it dispatches hash/eq through the
   interface itable (a compile-time-checked conformance), and must still settle
   the cross-kind numeric question (§Consequences) and whether scalars conform to
   the `Hashable` interface at all.

3. **For a mixed-kind key today, the typed workaround is a nominal sum.** A
   user-defined `enum Key { I(int), S(str), … }` with hand-written or `@derive`d
   `__hash__`/`__eq__` keeps the compile-time hashability guarantee and makes the
   cross-kind equality decision explicit and local, rather than baking a
   surprising global rule into every container.

## Consequences

- The `1 == 1.0` key-identity question is **not** settled by this ADR — it is
  deferred to any future `Hashable`-existential-key work, where it must be faced
  regardless of `Any` (interface `__eq__` is `Self`-typed, so cross-kind numeric
  collision is no more free through an itable than through a descriptor).
- `Any` remains fully supported as a container **value** — `list[Any]`, a
  `dict`/`channel` value (`dict[str, Any]`), a tuple field — unchanged by this
  decision (ADR 1724, #1728).
- No code change: `ZAP4094` and the "keys stay exact" stance already implement
  this decision. This ADR records that they are now intended behaviour, not a
  temporary gate awaiting #2159.

<!-- Related: `Any` epic ADR decisions/lang/1724-any-type.md (#1724); cross-type
equality decisions/lang/2179-cross-type-equality.md (#2179); container rejection
#1728 (ZAP4094); isinstance/eq #1727. -->
