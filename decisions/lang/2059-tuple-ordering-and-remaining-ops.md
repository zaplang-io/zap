---
title: Fixed tuples order lexicographically; method calls, call, item assignment, and `with` are rejected
status: Accepted
issue: 2059
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Tuple ordering, and the remaining tuple operations that panicked lowering

**Status:** Accepted

Companion to `decisions/lang/2172-tuple-builtin-protocol.md` (membership,
truthiness, `len`, iteration, `sum`). This record covers the tuple operations
that still panicked AST→ZIR lowering after #2172: ordering (`<` `<=` `>` `>=`,
the #1870 subset) and a cluster of unsupported forms (method calls, calling a
tuple, item assignment, `with`). Closes #2059 and #1870.

## Decision

A fixed (statically-sized, heterogeneous) tuple `(a, b, c)`:

- **Orders lexicographically** with CPython semantics for `<`, `<=`, `>`, `>=`.
  The first differing element decides, compared by that element's own ordering
  (`binop(Lt/Gt, ..)`), so every element type reuses the usual scalar ordering
  (numeric joins, `str` by contents, a nested tuple recurses). sema types the
  comparison as `bool` only when the two tuples are the same interned layout and
  the element types are themselves orderable, so the two operands always have
  equal arity and no trailing length comparison is needed; the comparison is
  fully unrolled over the known fields. `==` / `!=` (already element-wise, D-0049)
  are unchanged. This matches
  `decisions/lang/1475-vartuple-ordering-concat-slice.md`, which already
  specifies a variadic `tuple[T]` orders "like a fixed tuple". An element type
  with no ordering is a clean error naming that element type, never a panic.

- **Satisfies the `Comparable` generic bound** when every field satisfies it,
  recursively for nested fixed tuples. Generic comparisons use the same
  lexicographic order. This extension is recorded in
  [the bisect decision](../stdlib/1867-bisect-parity.md) (#1871).

- **Has no methods.** `t.count(x)` / `t.index(x)` / `t.__len__()` — and any other
  method — are a located `ZAP4065` ("value of type '…' has no method '…'"), the
  same family as the #1837 attribute-read rejection. CPython exposes `.count` and
  `.index`; Zap **defers** them (see Rationale). Use `t[i]`, `len(t)`, and
  `x in t`.

- **Is not callable.** `t()` is a clean lowering error ("a tuple is not
  callable"). CPython raises `TypeError`.

- **Is immutable.** `t[i] = v` is a clean lowering error ("a tuple is immutable
  and does not support item assignment"). CPython raises `TypeError`. Reading
  `t[i]` with a compile-time-constant index is unchanged (D-0049).

- **Is not a context manager.** `with t:` is a clean lowering error. CPython
  raises `TypeError`.

In every case the invariant is the floor the issue sets: **no tuple operation
panics the compiler** — each is either implemented or rejected with a diagnostic.

## Rationale

sema accepted all of these forms and AST→ZIR lowering had no tuple arm for them.
A tuple is lowered as an *anonymous* aggregate whose interned struct id sits past
`ctx.names` (which holds only user structs + tier-3 enums), so the generic
struct paths — operator-dunder dispatch (`struct_has_dunder`), `__call__`,
`__setitem__` (`call_dunder`), the `with` protocol, and method resolution —
indexed `ctx.names[sid]` **out of bounds and panicked** (#2059, #1870). As with
#2172, a crash is never acceptable regardless of the eventual semantics, so each
site had to become either working support or a clean diagnostic.

**Ordering is implemented** because it is unambiguous and already specified:
tuples are value aggregates with a known, equal arity on both sides, and #1475
already fixed the lexicographic rule for the variadic form. Element ordering
delegates to each element's own `<` / `>`, so an unorderable element surfaces the
element type's own clear error rather than a tuple-level special case.

**Method calls are deferred, not implemented.** CPython's `tuple.count` /
`tuple.index` compare the argument against each element by value. Over a
*heterogeneous, statically-typed* tuple this is awkward: a well-typed count/index
over `(1, "a")` must treat a type-mismatched element as "not equal" rather than a
type error, which is a distinct semantics from a normal `==`. Rejecting with a
located diagnostic satisfies the "never a panic" floor now and keeps the door
open; `len(t)`, indexing, and `x in t` already cover the common needs. (Cross-type
equality now returns a clean `false`, #2179 — so implementing `count`/`index`
is a plausible, self-contained follow-up if demand appears.)

**Call, item assignment, and `with` are rejected** because a tuple is a value
aggregate with no `__call__`, no `__setitem__`, and no `__enter__`/`__exit__` —
exactly as CPython rejects them (`TypeError`). These three reuse the same
lowering-level `ZAP6001` rejection path that every other non-callable /
non-subscriptable / non-manager type already uses (a scalar, a `list`, a `dict`),
so the tuple behaves consistently with its siblings rather than gaining a
tuple-only located error. (That those three rejections are reported from lowering
rather than sema, for *all* types, is a pre-existing uniform-locating gap noted
to the maintainer, not changed here.)

## Hardening

Independent of the per-operation handling, the struct-table lookups that panicked
are guarded at the source: `struct_has_dunder`, `forward_param_accepts`, and
`call_dunder` now look `ctx.names` up with a checked `.get()` and treat a missing
entry as "no such dunder / not supported". Any anonymous layout that reaches them
in future — a tuple, a `strview`/`bytesview`, a closure-environment record —
therefore fails closed with a diagnostic instead of an out-of-bounds panic.

## Alternatives considered

- **Implement `count`/`index`/`__len__`.** Deferred per the heterogeneity
  argument above; the floor is met by the clean rejection.
- **Make tuples callable / mutable / context managers.** Rejected — none has a
  Python meaning for a tuple; all raise `TypeError` in CPython.
- **Locate the call/item-assign/`with` rejections in sema.** Not done: the
  existing convention rejects these uniformly at lowering for every type, and a
  tuple-only sema path would be inconsistent. Making all three located-from-sema
  for every type is a separate, broader change.
