---
title: One element-store rule for every built-in collection mutator
status: Accepted
issue: 2558
pr:
date: 2026-12-23
domain: lang
supersedes:
superseded-by:
---

# One element-store rule for every built-in collection mutator

**Status:** Accepted.

## Decision

A value stored into a built-in collection is checked by sema, at the value,
with Zap type names. The check is one rule, `elem_store_ok`: the value must
convert to the element type by a conversion lowering builds (`coercible`), and
an existing collection value must keep its element representation (#2493).

| Store site | Before #2558 | Now |
|---|---|---|
| `list.append(x)` | unchecked; lowering ZAP6001, no location | ZAP4024 at `x` |
| `list.insert(i, x)` | `assignable` (rejected `T` → `Optional[T]`, conformer → interface) | store rule |
| `xs[i] = x`, `dq[i] = x`, `d[k] = x` | only a callable checked | ZAP4001 at `x` |
| `d[k] = x` key | unchecked | ZAP4001 at `k` |
| `xs[a:b] = ys` | unchecked | ZAP4001 at `ys` |
| `set.add/remove/discard/update`, `oset.add`, `dict.setdefault` default, `dict.update(k=v)` | `assignable \|\| coercible` (a mismatched callable slipped through) | store rule |
| `deque.append/appendleft/insert`, `deque.extend` of a list | `coercible` only | store rule (adds #2493) |
| `x in s` for a `set` / `oset` | unchecked; lowering ZAP6001, no location | ZAP4021 |

Conversions the rule admits, and lowering now builds at every site above:

- integer widening (`int32` into `list[int64]`);
- an integer into a `float64` element (`list[float64].append(1)`,
  `set[float64].add(n)`, `heap[float64].push(1)`, `xs[0:0] = [1]`). Before,
  `insert`, displays and indexed stores widened, while `append`, the set / oset
  mutators, `heap.push` / `replace` / `pushpop` and sliced stores failed in
  lowering. The maintainer chose widening over rejection (Python accepts these,
  and so did the neighbouring methods);
- a bare `T` into an `Optional[T]` element (`set[Optional[int64]].add(1)`,
  `update([1])`), wrapped in `Some` as a display member is (#2486);
- a conformer into an interface element, an exception upcast, a
  signature-compatible callable.

An untyped-literal element (`auto xs = [0]` is a list of literal `int`) stores
as its default type (`int64` / `float64`), the representation lowering built
it with; `xs.append(n)` with an `int64` `n` is accepted (and so are
`insert` / `remove` / `count` / `index`, which rejected it before).

Representation-changing pairs stay rejected, now with a location: `char` vs
`str` (typed list methods stay typed, 2541 ADR, Consequences), `bool` vs `int`,
`bytes` vs `str`, `int64` into `int32` (narrowing is explicit, D-0020),
`Optional[T]` into `T`, a non-conformer into an interface, a callable of
another signature, and a nested collection of another element type.

A membership probe (`x in s`) is a lookup, not a store: any fixed-width
integer probes an integer element (`n in set[int32]` stays accepted), and a
`char` / `str` pair compares by value (#2541).

A user type's `__setitem__` is not an element store and keeps its own typing.

## Lowering backstops

The representation checks lowering keeps (`append`, set / oset / heap
mutators, `in`, indexed and sliced stores, `deque.extend`, display elements)
now carry the span of the offending value, so a program that reaches one
(lowered without sema, or through a path sema does not see) still names its
source.

## Consequences

- Programs that lowering accepted by reinterpreting the stored word are now
  rejected: `xs[i] = True` into a `list[int64]` (and `int` into `list[bool]`),
  `xs[i] = n64` into a `list[int32]`, `"x"` into a `deque[bytes]` slot, a
  `list[str]` slice into a `list[bytes]`. No tracked `.zap` file in the
  repository changed outcome (`zap ir` over all 773, before and after).
- `x in s` on a set / oset is now type-checked; a mismatch that lowering
  rejected is a located ZAP4021.

## Not in scope (filed)

- `set[Iface]` / `dict[Iface, V]` of a non-`Hashable` interface (#2598).
- A bare `None` display argument for an `Optional` element in
  `extend` / `remove` / `count` / `index` / `update` / `get` (#2599).
- `heap[fn]` / `oset[fn]` container types (#2600).
- `dict.get` default typing, a read rather than a store (#2601).
