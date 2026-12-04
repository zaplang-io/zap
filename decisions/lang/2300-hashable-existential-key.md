---
title: `Hashable` as an existential hashed/ordered collection key
status: Accepted
issue: 2300
pr: 2308
date: 2026-12-03
domain: lang
supersedes:
superseded-by:
---

# `Hashable` as an existential hashed/ordered collection key

**Status:** Accepted — records the locked design for #2300. Follows the rejection
of `Any` keys (`decisions/lang/2159-any-not-a-hashable-key.md`): the composable
vehicle for a heterogeneous hashed key is the `Hashable` interface, not `Any`.
The two open forks (scalar admissibility; cross-kind numeric key identity) were
decided by the maintainer and are recorded here.

## Context

Zap deliberately kept hashed keys concrete: value positions in a collection gain
interface conformance (`#831`), but *key* positions stayed exact — "KEYS STAY
EXACT: an interface value is unhashable, so a conformer key is still rejected"
(`crates/sema/src/lib.rs`, the `assignable`/`coercible` key arms). `#2300` lifts
that for the `Hashable` interface so a single `set[Hashable]` / `dict[Hashable, _]`
can hold keys of different concrete hashable types at once — the existential
element form, distinct from the already-working monomorphized bound
`struct MyDict[K: Hashable, V]`.

The runtime substrate already exists. The bucketed dict/set SoA (`#837`/`#840`,
D-0156) hashes and compares keys by a 3-value key kind (`KEY_I64`, `KEY_STR`,
`KEY_FN`); a `KEY_FN` key carries a `{__hash__, __eq__}` function-pointer pair on
the table (`zaprt.c` `ZapHashFn`/`ZapEqFn`, `zap_key_hash`/`zap_key_eq`). An
interface value is the `{data, itable}` fat pointer (D-0016) and already boxes
into a heap cell that stores as one collection word.

## Decision

1. **A key position admits an interface element type that refines `Hashable`.**
   `set[I]`, `dict[I, _]`, `heap[I]`, `oset[I]`, and a key tuple holding `I` are
   admitted iff `I` is `Hashable` or an interface that refines it (so its itable
   carries `__hash__` and, via `Equatable`, `__eq__`). A concrete conformer
   coerces into the key interface at a key position, exactly as it already does
   at a value position (`#831`). An interface that does **not** refine `Hashable`
   remains rejected at a key position (a distinct, clear diagnostic).

2. **Dispatch is through the key's own itable, via a shared trampoline.** A
   `Hashable`-keyed table uses the existing `KEY_FN` path with one synthesized,
   type-independent `{hashfn, eqfn}` pair: `hashfn(cell)` loads the key cell's
   itable and calls its `__hash__` slot; `eqfn(a, b)` dispatches `__eq__`. Each
   key carries its own dispatch, so the table is heterogeneous without a
   per-table concrete fn pointer. No new SoA layout.

3. **Scalars, `str`, `bytes`, `char`, and tier-1 enums are admissible keys**
   (fork 1, decided: *include scalars*). These primitives do not box into an
   interface today (only named structs / tier-1 enums do). `#2300` synthesizes
   `Hashable` (+`Equatable`) conformance for them: a boxed primitive `Hashable`
   key carries a synthesized itable whose `__hash__` calls the existing intrinsic
   hash (`zap_i64_hash` / `zap_str_hash` / float hash #803 / …) and whose
   `__eq__` compares by value. Excluding them would leave the motivating
   heterogeneous-scalar case (dedup / mixed serde keys) unbuilt — a deferral this
   decision explicitly refuses.

4. **Key identity mirrors value `==` (fork 2, decided: *mirror #2179*).** Per the
   locked cross-type-equality rule (`decisions/lang/2179-cross-type-equality.md`),
   numeric kinds compare by value across kinds (`1 == 1.0 == True`). A
   `Hashable`-keyed table therefore treats `Hashable(1)`, `Hashable(1.0)`, and
   `Hashable(True)` as the **same key**: the primitive numeric `__hash__` shims
   normalize so that `hash(1) == hash(1.0) == hash(True)` (CPython's rule), and
   the `__eq__` trampoline compares two numeric keys by value across kinds. A
   non-numeric cross-kind pair (`int` vs `str`, two different struct types) is
   unequal — distinct keys — which is also exactly what `#2179` says, so for the
   non-numeric case the natural itable-identity gate is already correct. This
   keeps key identity and value equality in agreement and avoids reintroducing
   the `a == b`-yet-distinct-keys inconsistency that sank `Any` keys.

## Rationale

- **Compile-time hashability, composably.** Admitting only `Hashable`-refining
  key interfaces means a non-hashable type at a key position is a compile error,
  not a runtime failure — and the identical guarantee reaches user-defined
  containers through `[K: Hashable]`. This is the property `Any` keys could not
  provide (`#2159`).
- **Reuse the `KEY_FN` hook and the itable.** The heterogeneous dispatch is a
  trampoline over machinery that already exists; the SoA, the wyhash str path,
  and the i64 path are untouched for their existing concrete-key kinds.
- **Numeric normalization is the price of consistency.** Mirroring `#2179` for
  keys costs a small, finite set of primitive hash shims that canonicalize
  numeric values; the alternative (type-identity gate) is cheaper but
  reintroduces a semantic wart the project already rejected.

## Implementation status (PR #2308)

This PR lands the design for the **bare hashable primitives** — the int widths,
`bool`, `char`, `str`, `bytes`, and floats — which box into a single uniform
`$hashbox` carrier whose synthesized `__hash__`/`__eq__` route to the intrinsic
hash / by-value compare (Decision 3 and the numeric-identity half of Decision 4,
end-to-end). A heterogeneous `set[Hashable]` / `dict[Hashable, _]` of scalars,
strings and floats works, with `1`/`1.0`/`True` collapsing to one key and a
non-numeric cross-kind pair (`int` vs `str`) staying distinct.

**Scoped-out follow-up — struct / tuple / tier-1-enum conformer keys.** Decision
1's "a concrete conformer coerces into the key interface" and Decision 3's tier-1
enums are **not** yet implemented for a key position: a value struct / tuple /
enum conformer would need its auto-derived (or refined) `__hash__`/`__eq__`
exposed as *interface-dispatchable itable methods*, which the auto-derive does
not yet emit (codegen reports `'<T>____hash__' not implemented` when such a value
is boxed into a capability itable). Rather than crash, this PR rejects a
non-primitive conformer at a `Hashable` key position as a clean compile error
(sema `coercible_key` / `is_boxable_primitive_key`, with lowering
`conforms_to_iface_elem` as the backstop). Wiring derived dunders into the
capability itable so aggregate keys (and user-interface-refining-`Hashable`
struct keys) work is a tracked follow-up; the design above is unchanged and
remains the target.

The ordered containers `heap` / `oset` (which additionally need `Comparable`)
also remain a follow-up, as noted below.

## Consequences

- New primitive `Hashable`/`Equatable` conformers and a scalar→interface boxing
  arm (`coerce.rs`) are added; they are reused anywhere a primitive must present
  as a `Hashable` value, not only keys.
- The numeric key-hash normalization is a key-path concern; it does not change
  `hash()` as observed through the intrinsic `x.__hash__()` surface unless that
  surface is explicitly routed through it (out of scope here; the concrete-key
  `KEY_I64`/`KEY_STR` paths are unchanged for homogeneous `dict[int,_]` etc.).
- GC: a `Hashable` key cell is an ordinary boxed fat pointer the moving collector
  already traces/relocates; the trampoline re-reads the cell each probe (the SoA
  already tolerates a moving GC under `KEY_FN`).
- `heap[Hashable]` / `oset[Hashable]` (ordered) additionally need `Comparable`;
  this ADR covers the hashed positions (`set`/`dict`/`heap`-as-hash). Ordered
  semantics over a bare `Hashable` key remain governed by the existing
  `Comparable` requirement and are admitted only when the key interface also
  refines `Comparable`.

<!-- Related: Any-not-a-key decisions/lang/2159-any-not-a-hashable-key.md (#2159);
cross-type equality decisions/lang/2179-cross-type-equality.md (#2179); Any epic
decisions/lang/1724-any-type.md (#1724); bucketed dict/set D-0156 (#837/#840);
interface fat pointer D-0016. -->
