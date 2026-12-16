---
title: A generic interface used as a value type is monomorphized per instantiation
status: Accepted
issue: 2484
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# A generic interface used as a value type is monomorphized per instantiation

**Status:** Accepted. Amends
[1428-iface-value-position-conformance](1428-iface-value-position-conformance.md)
(lowering side only).

## Decision

When a generic interface appears with concrete type arguments in a value-type
position (a typed binding, a parameter, a return type, a field, a collection
element: `Sink[int64]`, `Store[str, float64]`), monomorphization emits a
concrete interface declaration for that instantiation, named like a generic
struct instance (`Sink$int64`), with the interface's type parameters
substituted into every method signature and its generic supertypes
instantiated the same way. The annotation is rewritten to that name.

IR lowering therefore registers one interface (one fat-pointer layout, one
dispatch-table slot order, one set of slot signatures) per instantiation. A
call through a `Sink[int64]` value passes an `int64` and a call through a
`Sink[float64]` value passes a `float64`, exactly the types of the conforming
struct's method, which the itable slot points at directly.

Not instantiated, and unchanged:

- A bound (`def f[X: Sink[int64]](X s)`): it is still checked statically and
  dispatched statically after monomorphization; no table is emitted.
- A generic interface that declares associated types: its projections are
  bound-only, so it keeps its single erased table.
- A bare generic interface name with no arguments, and the compiler-known
  `Iterator[T]` / `Iterable[T]`, which are not AST interface items.

## Rationale

Before, `resolve_ty` mapped every `Sink[...]` to the one interface id of
`Sink`, whose slot signatures resolved `E` once (to a pointer). A conforming
`put(self, int64 v)` was then called through a `(ptr, ptr)` slot type: lowering
rejected the `int64` argument ("cannot be used as `str`"), and a `float64`
parameter would have been passed in the wrong register class.

Options considered:

1. **Per-instantiation interfaces (chosen).** Reuses the machinery generic
   structs already use (mangled instance names, the worklist), needs no
   codegen change (the itable is built per `(concrete type, interface id)`, by
   method name, and points at the concrete method), and gives every slot its
   exact signature.
2. **A boxing thunk per slot** adapting an erased word to the concrete
   parameter type. Needs a uniform erased representation for every type
   (boxing scalars and value structs on every call), a thunk per
   `(concrete, method)`, and a GC-safe encoding of integers in pointer slots.
   More code and slower, for no gain.
3. **A per-call-site signature override** on `IfaceCall`. Lowering does not
   know the call site's instantiation: the IR type of an interface value is
   the erased fat pointer, so the arguments would have to be threaded through
   every value path.
4. **A located error.** The minimum the issue allowed; rejected because the
   real fix is small.

## Consequences

- `Sink[int64]` and `Sink[str]` are distinct IR types. Sema already treats them
  as distinct (`Ty::Iface` carries the arguments, #1428), so no new conversion
  between them is needed.
- Each instantiation adds one interface layout and, per conforming concrete
  type actually converted to it, one itable.
- Sema still rejects three valid forms (#2495): a generic struct instance
  conforming to a generic interface (`Source[str] s = Box[str](...)`), a
  generic supertype's arguments (`interface Bag[E]: Source[E]`), and inferring
  a generic function's `E` from a `Sink[E]` parameter. Lowering already
  handles all three.
