---
title: None is a value of every interface type, and every read through the pair is null-safe
status: Locked
issue: 2562
pr:
date: 2026-12-23
domain: lang
supersedes:
superseded-by:
---

# `None` is a value of every interface type

**Status:** Locked. Follows from D-0014, which lists interfaces among the
nullable reference types, and from the #1489 null-dereference ADR.

## Decision

`None` is assignable to a non-`Optional` interface type wherever an interface
value is accepted. That includes positional, keyword and defaulted parameters,
returns, locals, struct fields, tuple fields, list and dict elements, variadic
`*args` and `**kwargs` collectors, and a generic `T` bound to an interface.
Sema keeps accepting these positions, and no new diagnostic is added. The
`None` interface value is the null word, so `r is None` holds.

Passing or storing a `None` interface never reads through the `{data, itable}`
pair. The operations that do read the pair have defined behaviour on `None`:

| Operation on a `None` interface | Behaviour |
|---|---|
| method call `r.m(...)` | raises a located, catchable `NullReferenceError` (`null dereference calling method 'm' on 'Iface' at file:line`), the MethodReceiver site from #1489/#1493 |
| `print(r)`, `str(r)`, `f"{r}"`, `repr`, and nested in a struct / list render | renders `None`, as for a `None` `Optional` |
| heap copy for a collection element, field or `Optional` payload | null stays null (field and `Optional` copies since #2566; collection elements from this change) |
| `print(..., file=w)` with a `None` `TextWriter` (or writer struct) | writes to standard output, matching Python's `file=None` |

### Crossing the by-value ABI

An interface pair is passed and returned **by value** as `{data, itable}`
(D-0016). That is the one reference type wider than a word, and its layout is
forced inline. In the function body, a `None` interface is the null word. So
codegen encodes it at every by-value boundary as the all-null pair:

- **Call argument and `ret`:** the pair is loaded through
  `select(isnull(p), @zap.iface.none, p)`, so a null `p` reads a constant
  `{null, null}` instead of dereferencing null.
- **Callee parameter spill and call-result spill:** a pair whose itable is null
  (a real pair always has one) becomes the null word again, so `item is None`
  holds in the callee and in the caller of a function that returns `None`.

This covers direct calls and `invoke`s, interface-method arguments and
returns, function values and closures (including captures), and `spawn`
arguments. Before this, the call site loaded the pair through the null
pointer. LLVM treats that as undefined behaviour and drops the rest of the
caller. That is the issue's `ignore(None)` crash: a `SIGILL` on macOS and a
`SIGSEGV` on Linux, even though the callee never uses the parameter. A bare
`None` argument to an interface method or a `spawn`ed function is lowered
against the parameter type. Before, both failed with ZAP6001.

Widening a reference struct to an interface preserves `None`. A `None` `Measure`
widened to `Reading` is the `None` interface, not a pair whose `data` word is
null, so `widen(m) is None` holds for a null `m`. These widen with no check:
- a constructor result built in the same block, which is never null
- a value struct, which is never null (D-0014)
- a tier-3 enum, whose unit variant is a null-pointer value and is not `None`

An interface value stored into a collection slot always gets a heap copy of
its pair, and the copy is null-guarded. This applies to an indexed store
(`xs[i] = r`, `d[k] = r`), a variadic list and a `**kwargs` dict, as it already
did for a literal, `append` or `insert`. Before this change those three
positions kept a pointer to a possibly stack-backed pair, which dangled once
the storing frame returned (the #2552 failure, in positions #2563 did not
cover).

## Rationale

The issue asked whether `None` for an interface parameter should be rejected
by sema or follow the nullable-reference semantics. D-0014 already decides
this: interfaces are listed with `str`, `list`, `dict` and struct instances as
nullable, and "member access / method call on `None` throws". Rejecting `None`
would be a language change that contradicts a Locked decision, and it would
break the `Reading item = None` deferred-init pattern that the #2552 golden and
existing code rely on.

So the fix makes every read through the pair null-safe, which is the #1489
approach: the guard sits at the dereference, not at construction. The
interface method receiver was the one #1489 MethodReceiver site still
unguarded. The struct receiver guard (#1541) deliberately skipped interfaces,
so `r.read()` on `None` loaded the itable through null. In LLVM a load
through a constant null is undefined behaviour and is folded to a trap, which
is how a `None` argument became a `SIGILL` that `try` could not catch.

Rendering `None` as `None`, instead of raising, matches Python (`print(None)`)
and the existing `Optional` render. Treating a `None` writer as stdout matches
Python's `print(file=None)`.

## Consequences

- Passing or returning an interface by value costs one compare and select on
  each side of the boundary. LLVM folds it away where the pair's address is
  known to be non-null, such as a fresh alloca.
- A method call on an interface value costs one `IsNull` and a not-taken
  branch, the same as a reference-struct receiver (#1541). `Optional[Iface]`
  paths keep their existing behaviour (`is_none`, `unwrap`).
- Widening a possibly-null reference struct to an interface costs one
  `IsNull` and a branch. A widening known to be non-null (fresh constructor,
  value struct, enum) is unchanged.
- An indexed store, variadic element or `**kwargs` value of interface type
  now allocates a heap copy of the pair, which a literal or `append` already
  did.
- An indexed store of a concrete conformer into an interface-typed slot
  (`xs[i] = Measure(1)`, `d["k"] = Fixed(2)`, `xs[i] = Color.Green`) now widens
  to the interface, using the same conformance rule as a list literal or
  `append` (#829). Before, lowering rejected it with ZAP6001 (#2573). Sema
  still rejects a value that does not conform.
- Unchanged, and tracked separately: interface-to-interface widening is still
  unsupported, and printing a `None` *reference struct* still reads its fields
  through null (#2572).

Related: D-0014, D-0016, #1489 / #1493 / #1541 (NullReferenceError sites),
#2552 / #2563 / #2566 (interface pair ownership and null-guarded copies).
