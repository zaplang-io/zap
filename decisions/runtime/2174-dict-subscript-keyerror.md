---
title: dict subscript `d[k]` raises KeyError on a missing key
status: Accepted
issue: 2174
pr:
date: 2026-11-30
domain: runtime
supersedes:
superseded-by:
---

# `d[k]` raises `KeyError` on a missing key

**Status:** Accepted

## Decision

Indexing a `dict` with an **absent key** — `d[k]` — raises a catchable
`KeyError` (exception id `ZAP_EXC_KEY_ERROR = 7`, under `LookupError` ⊂
`Exception`), matching CPython, instead of silently returning the zeroed slot
word (`0` / `None` / `0.0`). This aligns the implementation with SPEC §18, which
already specifies `d[key]` as *faulting on a miss* (the documented contrast with
`d.get(key)`). The same raise applies to the read half of `d[k] OP= v`.

The non-raising lookup is unchanged: `d.get(k)` / `d.get(k, default)` keep
returning `Optional[V]` / the default on a miss, so the two surfaces are
deliberately distinct runtime entry points — `zap_dict_index_*` (raising,
subscript) vs. `zap_dict_get_*` (non-raising, `.get`).

## Rationale

A silent wrong-answer on a missing key is the most dangerous defect class: a
typo'd or absent key reads back as a plausible `0`/`""`/`None` and the program
continues with corrupt data. Every sibling lookup already raises on a bad
access — list/`str`/`bytes`/`bytearray`/deque indexing raise `IndexError`
(#383/#1566) — so the dict subscript was the lone silent outlier.

Implementation options considered:

- **Make `zap_dict_get_*` itself raise** — rejected: that family also backs
  `.get()`, dict equality, merge, and comprehensions, which must *not* raise on
  a miss. The subscript needs a distinct entry point.
- **Membership probe then get (`contains` + `get`)** — rejected: two hash
  probes per subscript, a measurable regression on the hottest dict path.
- **Single-probe `zap_dict_index` that raises on a miss** — chosen: one probe
  (the same open-addressing walk as `zap_dict_get_slow`), returns the value word
  on a hit and `zap_panic_typed(ZAP_EXC_KEY_ERROR, repr(key))` on a miss. The
  typed wrappers reinterpret the value word exactly like `zap_dict_get_*`, so no
  value kind changes bit-for-bit.

The lowering emits `zap_dict_index_*` through `throwing_call` (an `Inst::Invoke`
to the active landing pad inside a `try`, a plain `call` otherwise) so a local
`try`/`except KeyError` catches it — the #1566 unwind-edge requirement, the same
one list/`str`/float-key faults rely on. A missed edge would terminate the
process (the #1566 failure mode); routing *every* key kind through the edge also
covers the float-key NaN `ValueError` (#803) and a struct (`fn`) key's
user `__hash__`/`__eq__` raising.

## Consequences

- `d[missing]` now exits 1 uncaught (CPython parity) or is caught by
  `except KeyError` / `except LookupError` / `except Exception`.
- The `KeyError` message renders the key the way CPython's `KeyError: <repr>`
  does: decimal for an integer key, the quoted `str` repr for a string key, the
  float repr for a float key. **v1 simplification:** `bool`/`char`/`enum` keys
  share the integer path (their physical word prints decimal, not `True`/`'c'`/
  `Name.X`), and a struct/tuple (`fn`) key uses a generic `<key>` placeholder
  rather than running its `__repr__` from the runtime. The exception *type* and
  catchability are exact for every key kind.
- **Perf (opt-in LTO only):** because the typed `zap_dict_index_*` wrapper can
  now throw, it is no longer `nounwind`, so whole-program LTO (`ZAP_LTO=1`, OFF
  by default) under the precise Immix collector does not fold the hot `d[k]`
  read across the program↔runtime boundary the way it folds the non-raising
  `zap_dict_get_*`. The wrapper keeps `zap_dict_get`'s `always_inline` fast /
  `noinline`-`cold` slow split, so the probe is still cheap, and the default
  object-link build calls the wrapper out of line either way — so there is no
  change to the default build. The `.get()` / `in` / equality / iteration probe
  (`zap_dict_get_*`) still inlines under LTO; the `lto` regression test tracks
  that path. Restoring the cross-boundary LTO fold for the raising read (e.g. a
  `nounwind` probe + separate cold raise) is a possible follow-up.
- **Out of scope / follow-up:** `del d[k]` on a missing key stays a silent no-op
  (CPython raises `KeyError` there too); aligning it is a separate change. The
  read path — the silent wrong-answer — is the dangerous half and is fixed here.

Part of the #1216/#614 parity sweep (epic #2171). Builds on the catchable-errors
machinery in [lang/1566-catchable-input-errors](../lang/1566-catchable-input-errors.md).
