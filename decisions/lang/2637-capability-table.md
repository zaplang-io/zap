---
title: One capability table for protocol operations, read by sema and lowering
status: Accepted
issue: 2641
pr:
date: 2026-12-26
domain: lang
supersedes:
superseded-by:
---

# One capability table for protocol operations, read by sema and lowering

**Status:** Accepted (Discussion #2637, epic #2645). CAP-1 (#2641) lands the
module and the `len` / `in` rows; CAP-2 (#2642) the subscript load / store /
`del` rows; CAP-3 (#2643) the slice load / store rows; CAP-4 (#2644) the
iteration and collection element support rows. The borrowed-view cells were
amended by decisions/lang/2668-view-index-slice-iter.md (#2668, #2670, #2676,
#2677). The byte / list mutation cells were amended by #2669 (`del b[i]`),
#2671 (bytearray and array slice store), #2682 / #2685 (array region stores
through a slice axis or a partial integer index) and #2683 (the slice-`del`
row). The range slice cell and the advanced-subscript stores were amended by
#2662 (`r[a:b:k]` is a range), #2686 / #2689 / #2690 / #2691 (every store
through an index array or a mask is one advanced selection) and #2696 (a
slice-expression index part is a value).

## Decision

1. **Scope: type-shape rules only.** The table decides which operand *shapes*
   a protocol operation (`len`, `in`, index, slice, iteration, element support)
   accepts, how lowering emits each accepted shape, and the diagnostic for each
   rejected one. Assignability, overload selection, narrowing, inference and
   checks at generic specialization stay in code.
2. **Home: `zapc_sema_types::cap`.** It is the lowest crate sema, mono and ir
   all depend on, and the one that can see the source `Ty`. It gains a
   dependency on the leaf `zapc_diag` (for `ErrorCode`). Name-keyed builtin and
   prelude-constructor signatures stay next to `crates/syntax/src/seam_sigs.rs`.
3. **Repeat, don't record.** Each row is a pure function
   `(Shape, per-stage dunder answers) -> Cap { Lower(strategy) | Reject { code,
   template } | Defer }`. Sema calls it on the source type (`cap::sema_shape`);
   lowering calls it again on its concrete ZIR type (`FnLower::cap_shape`). No
   strategy is stored in the `TypeMap`: a generic body has no sema-time answer,
   and span keying collides between prelude and user code (#2234) and with
   spans lowering reuses for code it synthesizes.
4. **Agreement assertion.** In debug builds lowering compares its shape with the
   shape of sema's recorded type for the same operand (`TypeMap::type_at`)
   whenever sema's cell was decided (not `Defer`), through the #2621
   `backstop()`. Operands the compiler synthesized (rooted at a `$` name:
   `key=len`'s `$heap_key_item`, `@cache`'s `$k` / `fib$cache`) are skipped:
   they carry a borrowed span.
5. **Tracking:** its own epic, #2645, a sub-issue of #2620.

### The shape vocabulary

`Shape` is a flat enum both type models reach: `Str, Bytes, ByteArray, StrView,
BytesView, List, VarTuple, Tuple, Dict, Set, OSet, Heap, Deque, Array, Range,
Optional, Struct, Exception, Iface, Scalar, Fn, Chan, Handle, Dynamic, Other`.
Payload types are not part of the key. A data (tier-3) enum is a `Struct` (it
lowers to one and its dunders apply); a tier-1 enum is a `Scalar` (an unboxed
integer, #2190). A nominal name sema cannot resolve to a struct, enum,
exception or interface (a generic type variable) is `Dynamic`.

### The `len` and `in` rows (CAP-1)

| Shape | `len` | `in` (container on the right) |
|---|---|---|
| `Str` | `zap_str_len_cp` (codepoints) | substring search |
| `Bytes` | `zap_str_len` (bytes) | int byte value or `bytes` subsequence |
| `ByteArray` | `zap_bytearray_len` | int byte value (new); any bytes-like subsequence (#2700) |
| `StrView` / `BytesView` | codepoint count / length field | substring over the borrowed bytes (new); a `bytesview` also takes an int byte value, like `bytes` (#2677) |
| `List` | `zap_list_len` | `==` scan |
| `VarTuple` | `zap_list_len` | `==` scan of the frozen buffer (new) |
| `Tuple` | static arity | per-field `==` |
| `Dict` / `Set` / `OSet` / `Heap` | runtime length | key / member probe |
| `Deque` | runtime length | snapshot, then `==` scan |
| `Array` | `zap_array_len` | NumPy's `(a == x).any()` for a real scalar probe, `zap_array_contains` ([lang/2667](2667-array-in-tuple-constants.md)) |
| `Range` | `zap_range_len` (`throws`) | O(1) `zap_range_contains` for an integer probe, `==` scan otherwise (new) |
| `Optional` | **Reject** ZAP4102 (unwrap first) | **Reject** ZAP4102 |
| `Struct` | `__len__`, else **Reject** ZAP4071 | `__contains__`, else iterate and `==`, else **Reject** ZAP4072 |
| `Exception` | length of the message | substring of the message |
| `Scalar` / `Fn` / `Chan` / `Handle` / `Other` | **Reject** ZAP4024 | **Reject** ZAP4072 |
| `Iface` / `Dynamic` | `Defer` | `Defer` |

`len()` takes exactly one argument (`cap::LEN_ARITY`, ZAP4025). A rejection is
reported at the operand (for `in`, the right operand) with the source type name
(`Ty::display()`), never a mangled ZIR name. A literal `None` operand is the
`None` scalar. The `in` strategies keep their element-probe rules (a set probe
must convert to the element type, a `str` / `strview` needs a text probe,
`range` a number), reported at the whole expression with ZAP4021. The
byte-like and array probe rules are a table cell of their own since #2667 /
#2700, `contains_probe_cap(strategy, ProbeShape)`: `bytes`, `bytearray` and
`bytesview` take an int or `bool` byte value (outside 0..=255 raises
`ValueError`, #2679) or any bytes-like subsequence, and `array` takes a real
scalar ([lang/2667](2667-array-in-tuple-constants.md)).

A tier-1 enum that declares `__len__` / `__contains__` / `__iter__` is left to
lowering (`Defer` in sema), which reports a located error: whether such a dunder
takes effect is #2639's decision, not the table's.

### The subscript rows (CAP-2)

Subscript load `c[i]`, store `c[i] = v` and `del c[i]` share one key:
(container `Shape`, `IndexShape`). `IndexShape` is `Int` (a fixed-width
integer, an untyped literal, `bool`, a tier-1 enum), `Array` (a mask or gather),
`Axes` (a tuple index `m[i, j]`), `Other` and `Dynamic` (`py`, a type variable,
an earlier error; never rejected). A cell is the container half
(`index_*_container_cap`), then `index_operand_cap` on what the chosen strategy
does with its index (`IndexPos`): an integer position rejects any non-`Int`
index, an array subscript rejects `Other`, and a dict key, a fixed tuple's
constant index and a dunder argument are left to assignability in code.

| Shape | load | store | `del` |
|---|---|---|---|
| `List` | `zap_list_get_*` | `zap_list_set_*` | `zap_list_del_at` |
| `VarTuple` | `zap_list_get_*` | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 |
| `Deque` | `zap_deque_get_*` | `zap_deque_set_*` | `zap_deque_del` |
| `Dict` | `zap_dict_index_*` (any key) | `zap_dict_set_*` | `zap_dict_del_*` |
| `Str` / `Bytes` | codepoint `char` / byte `int64` | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 |
| `ByteArray` | `zap_bytearray_get` | `zap_bytearray_set` | `zap_bytearray_del_at` (#2669) |
| `Range` | `zap_range_get` | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 |
| `Array` | scalar or rank-reduced view (int / mask / gather / axes) | element store, a region store through the read's view (a slice axis or a partial integer index, #2682 / #2685), or an advanced-selection store (an index array or a mask among the parts, #2686) | **Reject** ZAP4024 |
| `Tuple` | constant field (ZAP4050 / ZAP4051 in code) | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 |
| `Struct` / `Exception` | `__getitem__`, else **Reject** ZAP4071 | `__setitem__`, else **Reject** ZAP4071 | `__delitem__`, else **Reject** ZAP4071 |
| `Optional` | **Reject** ZAP4102 (unwrap first) | **Reject** ZAP4102 | **Reject** ZAP4102 |
| `StrView` / `BytesView` | the window's codepoint `char` / byte `int64`, read in place (#2668) | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 |
| `Set` / `OSet` / `Heap` / `Scalar` / `Fn` / `Chan` / `Handle` / `Other` | **Reject** ZAP4024 | **Reject** ZAP4024 | **Reject** ZAP4024 |
| `Iface` / `Dynamic` | `Defer` | `Defer` | `Defer` |

A container rejection is reported at the container with its source type; an
index rejection at the index, named by the index's type (`indices must be
integers, not str`). `c[i] OP= v` reads the load cell, then the store cell, of
the same container (so `q[i] += v` on a `deque` and `b[i] += v` on a `bytearray`
lower too). The opaque handles keep their per-family message ("a tls handle
cannot be indexed"). `JsonValue` reads through its prelude adapters and has no
`__setitem__` / `__delitem__`. A tier-1 enum declaring a subscript dunder is
`Defer`, as for `len` / `in` (#2639). Sema learns the operation from the
statement (`Stmt::Assign` / `AssignChain` / `AugAssign` / `Del`) through a
one-shot `SubscriptOp`, which only the outermost subscript of the target takes.

### The slice rows (CAP-3)

Slice load `c[lo:hi:step]`, store `c[lo:hi:step] = ys` and `del c[lo:hi:step]`
(#2683) share one key:
(container `Shape`, `SliceForm`, the `IndexShape` of each written bound). They
reuse CAP-2's index-shape vocabulary for the bounds. `SliceForm` is `Unit`
when the step is absent, the literal `None` or the constant `1`, and
`Stepped` otherwise. Only a borrowed view reads it. A cell is the container
half (`slice_{get,set,del}_container_cap`), then `slice_bound_cap` on every
written bound. Every strategy takes integer bounds: `Int` and `Dynamic` pass,
and an `Array`, `Axes` or `Other` bound is ZAP4024 at the bound ("slice
indices must be integers or None, not float64"). A literal `None` bound is an
omitted bound, as in Python (`s[None:2]` is `s[:2]`), and never reaches the
table.

| Shape | load | store | `del` |
|---|---|---|---|
| `Str` | `zap_str_slice`, by codepoint | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 (immutable) |
| `Bytes` | `zap_bytes_slice` | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 (immutable) |
| `ByteArray` | `zap_bytearray_slice` | `zap_bytearray_set_slice` (splice / extended, from bytes, bytearray or `list[int]`, #2671) | `zap_bytearray_del_slice` |
| `List` | `zap_list_slice` (a copy) | `zap_list_set_slice` (splice / extended) | `zap_list_del_slice` |
| `VarTuple` | `zap_list_slice`, relabelled `tuple[T, ...]` | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 (immutable) |
| `Array` | a view: `zap_array_slice` (1-D unit) or `zap_array_slice_axis` | a region store through the `zap_array_slice_axis` view (#2671) | **Reject** ZAP4024 (fixed shape) |
| `Tuple` | the kept fields, chosen at compile time (constant bounds, ZAP4051) | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 (immutable) |
| `StrView` / `BytesView` | `Unit`: a sub-view (`v.view(lo, hi)`); `Stepped`: an owned `str` / `bytes` copy (#2670) | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 (immutable) |
| `Range` | `zap_range_slice`: a new `range` (#2662) | **Reject** ZAP4024 (immutable) | **Reject** ZAP4024 (immutable) |
| `Optional` | **Reject** ZAP4102 (unwrap first) | **Reject** ZAP4102 | **Reject** ZAP4102 |
| `Struct` / `Exception` | **Reject** ZAP4071 (no slice objects, #1391) | **Reject** ZAP4071 | **Reject** ZAP4071 |
| `Deque` / `Dict` / `Set` / `OSet` / `Heap` / `Scalar` / `Fn` / `Chan` / `Handle` / `Other` | **Reject** ZAP4024 | **Reject** ZAP4024 | **Reject** ZAP4024 |
| `Iface` / `Dynamic` | `Defer` | `Defer` | `Defer` |

The `str`, `bytes`, `bytearray`, list, array and range strategies raise a catchable
`ValueError` on a zero step at run time. A fixed tuple's slice needs constant
bounds, because its result type depends on them. A bound (and a fixed-tuple
index) is any constant the shared folder `cap::const_tuple_int` folds, since
#2672 / #2699 ([lang/2667](2667-array-in-tuple-constants.md)). It is typed and lowered from
one function, `cap::static_slice_indices`, which uses Python's
`PySlice_AdjustIndices` rules, so the two stages cannot pick different fields.
A zero step there is a compile error (ZAP4024). A struct's `__getitem__` takes
an index value and Zap has no slice object, so a struct is rejected whether or
not it defines the dunder (#1391 decides slice objects). The opaque handles
keep their per-family message ("a tls handle cannot be sliced"). A slice
aug-assignment (`xs[1:3] += ys`) keeps the load row (#2628), so it has no row.
A slice `del` has no length rule (an extended slice removes every selected
index), and a bytearray slice store's right-hand side is checked in code
(bytes, bytearray or `list[int]`, else ZAP4001 at the value), as a list
splice's element type is. Both runtime calls raise a catchable `ValueError` on
a zero step, and the bytearray store also raises it on an extended-slice length
mismatch or a byte outside `0..=255`, after the slice is resolved (CPython's
order).

An array region store (`a[i:j] = v`, `m[:, 0] = v`, `m[0] = v`, and the `OP=`
forms) follows NumPy. Lowering builds the view a read of the same subscript
builds and writes through it. `zap_array_assign_scalar` fills it, and
`zap_array_assign_array` broadcasts an array to it, raising `ValueError` with
NumPy's message on a mismatch and snapshotting the value first, so an
overlapping value reads the old elements. The region never changes shape.
Sema decides region versus scalar slot from the index syntax and the array's
rank, and takes a numeric scalar or an array value (ZAP4001 otherwise).

A store through an advanced subscript, one with an index array or a mask
among its parts (`a[ix] = v`, `a[mk] = v`, `m[ix, 0:1] = v`, `m[0, ix] = v`,
`m[ix, jx] = v`, `m[:, mk] = v`, and the `OP=` and chained forms), is ONE
advanced selection (#2686, #2689, #2690). Lowering resolves the subscript into
the per-axis spec and index-array list that the `zap_array_fancy` read of the
same subscript builds (`fancy_select`), so a store writes exactly the elements
that read returns, in the same order. A mask part's shape is checked against
the axes it consumes (IndexError, #2691) before `zap_array_nonzero_axis`
expands it. `zap_array_fancy_assign_scalar` fills the selection, and
`zap_array_fancy_assign_array` broadcasts a value array to the selection's
shape (NumPy's `shape mismatch: value array of shape (3,) could not be
broadcast to indexing result of shape (2,2)` ValueError). Both check every
index before they write anything (NumPy's `index 5 is out of bounds for axis 0
with size 3` IndexError), snapshot the value so that an overlapping value
reads the old elements, write a duplicate index in order (the last write
wins), and cast to the target dtype as a region store does. An `OP=` reads the
selection once (a copy, so a duplicate index is combined once), combines, and
writes back through the same spec. Each index is evaluated exactly once. The
per-kind `zap_array_scatter_*` and `zap_array_mask_assign_*` kernels are gone.
A lone index array or mask READ keeps its `zap_array_take` /
`zap_array_mask_select` fast path. Sema takes the region store's values. A
subscript part that is a slice EXPRESSION (`ix[0:1]`) is an ordinary value:
only a `SliceSpec` is an axis slice (#2696).

A range slice (#2662) is a new `range`, as in CPython (`range(10)[2:8:2]` is
`range(2, 8, 2)`), not a list: the slice is resolved against `len(r)` like
every sequence slice, and the result is `range(r.start + i0 * r.step,
r.start + i1 * r.step, r.step * k)` (CPython's `compute_slice`). A zero step
raises ValueError. The runtime `ZapRange` keeps the written `stop`, so a range
renders as CPython's `range(start, stop[, step])` (#2692). It is int64-bounded:
a range longer than int64 (as for `len`), or a result bound or step outside
int64, raises OverflowError where CPython would return a range with big-int
bounds.

### The iteration row (CAP-4)

Statement `for`, comprehensions, generator expressions and every builtin that
consumes an iterable read one row, `iter_cap(shape, iterable)`. The two
lowering dispatchers (`lower_for` and `iterate_with`) emit a different loop for
some strategies, but take the same strategy for every shape, and sema derives
the element type from where the strategy says it comes from
(`IterStrategy::elem`). `iterable` is the stage's answer for a nominal type: it
defines `__iter__`, or `__next__` itself (D-0048), or it is an `Iterator[T]` /
`Iterable[T]` interface value. The header forms `range(...)`, `enumerate(...)`,
`zip(...)` and `for m in Enum` are syntax, not values, and stay outside it.

| Shape | strategy | element |
|---|---|---|
| `List` / `VarTuple` | walk by index | `T` |
| `Set` / `Heap` / `Deque` / `OSet` | walk a snapshot list | `T` |
| `Dict` | walk the key list | `K` |
| `Str` | codepoints | `char` |
| `Bytes` / `ByteArray` | bytes | `int64` |
| `Range` | `zap_range_get` by index | `int64` |
| `Tuple` | fields materialized into a list | the shared field type (a mixed tuple is ZAP4070, #2172) |
| `Struct` / `Iface` | `__iter__` + `__next__` if iterable, else **Reject** ZAP4070 | `__next__`'s `T` |
| `Optional` | **Reject** ZAP4070 (unwrap first) | |
| `StrView` / `BytesView` | the window, walked in place (#2676) | `char` / `int64` |
| `Exception` | **Reject** ZAP4070 (not a container, #2664) | |
| `Scalar` / `Fn` / `Chan` / `Handle` / `Other` | **Reject** ZAP4070 | |
| `Array` | `Defer`: **undecided** (#2627); sema accepts with an `Unknown` element, lowering reports it | |
| `Dynamic` | `Defer` | `Unknown` |

A rejection is reported at the iterable, with its source type. A type variable
and `Any` stay rejected in sema, as before the table (there is no bound or
descriptor path for iteration yet). A tier-1 enum declaring `__iter__` is
`Defer` in sema (#2639).

### The element row (CAP-4)

`elem_cap(ElemShape, ElemPos)` decides whether an element type can be stored
in a position and as which ZIR `Elem` kind. `ElemShape` is finer than `Shape`
(the scalars differ in what the uniform 8-byte element word can read back);
`ElemPos` is `Value` (a `list` / `deque` / `tuple[T, ...]` element, a `dict`
value), `Channel` (same cells as `Value`), `Key` (a `dict` key, a `set` /
`oset` member), `Heap` (stored like a key) and `TupleField` (a field of a tuple
stored in a collection: only the #928 rule applies there).

| Element | `Value` / `Channel` | `Key` / `Heap` | `TupleField` |
|---|---|---|---|
| `bool` / `char` / signed int / tier-1 enum / `None` / `float64` | word | word | field |
| `str` / `bytes` / nested collection / `tuple[T, ...]` / struct / function / opaque | pointer word | pointer word | field |
| `complex` | `ZapComplex` word | **Reject** ZAP4024 | **Reject** ZAP4024 |
| `bigint` | **Reject** ZAP4024 | **Reject** ZAP4024 | **Reject** ZAP4024 |
| `float32` | **Reject** ZAP4027 | **Reject** ZAP4027 | field |
| unsigned | **Reject** ZAP4024 (#2518) | **Reject** ZAP4024 | field |
| `cptr` / `cstr` | **Reject** ZAP4024 (#2666) | **Reject** ZAP4024 | field |
| `cvoid` | **Reject** ZAP4024 | **Reject** ZAP4024 | field |

The bound half, `elem_bound_cap(pos, hashable, orderable)`, rejects a key that
is not `Hashable` and a heap element that is not orderable. Only sema answers
those flags (its struct method tables, #2516 / #2517); lowering's `elem_kind`
has no method tables and reads the representation half only, with `Key` as its
position (no `complex`); `value_elem_kind` reads `Value`. Sema walks every
collection type it checks (annotations, expressions, constructors, and a
variadic / `**kw` collector parameter, #2628) with one function,
`check_collection_elements`.

## Rationale

Sema and lowering each kept a copy of these facts, and the #2616 audit found
every drift between the copies: sema too loose (invalid code passes sema and
fails late with an unlocated `ZAP6001`), or lowering missing a shape sema
accepts. The #2621 gate detects drift; one table stops new drift being written.

- **Recording** the strategy in the `TypeMap` was rejected: generic bodies (361
  `len` sites in the spike's corpus run) have no sema-time answer, and span
  keying is unsafe (#2234, synthesized code). Repeating costs a `match` on a
  `Copy` enum, and the cross-check found a silent miscompile (#2638) on its
  first corpus run.
- **A `syntax`-level table** (next to `seam_sigs`) cannot see `Ty`; **a new
  crate** would sit exactly where `sema_types` already is.
- **A fully declarative table** would have to encode assignability for overload
  selection. Cells stay flat; `Dunder` and `Defer` are the only exits into code.

## Consequences

- A protocol operation's shape rules are written once. A new shape is a new
  `Shape` variant, and the generated grid (`crates/sema_types/src/cap/tests.rs`)
  fails until every row decides it.
- Every PR in epic #2645 keeps `zap ir` byte-identical for the programs it does
  not intend to change, does not grow the set of corpus files sema rejects, and
  deletes its lines from `tests/sema_lower_allowlist.txt`.
- Comparisons (step 2) and builtin / prelude-constructor signatures (step 3) get
  their own epics.
