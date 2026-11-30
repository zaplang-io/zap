---
title: gc gains disable/enable/isenabled/get_count; byte threshold omitted pending the pacer
status: Accepted
issue: 2082
pr:
date: 2026-11-30
domain: stdlib
supersedes:
superseded-by:
---

# gc automatic-collection control

**Status:** Accepted

## Decision

The `gc` module gains four controls, each zero-argument:

- `gc.disable()` — turn **automatic** collection off, process-wide.
- `gc.enable()` — turn it back on.
- `gc.isenabled() -> bool` — whether automatic collection is on.
- `gc.get_count() -> int64` — bytes allocated since the last collection.

Semantics, identical on both the precise Immix collector and the conservative
Boehm fallback:

- **`disable` is a plain process-wide flag** (Python's model), not a nesting
  counter: repeated `disable()`/`enable()` are idempotent, and concurrent calls
  are last-writer-wins. It suppresses only *automatic* (allocation/safepoint- or
  heuristic-driven) collection.
- **`gc.collect()` still collects while disabled**, on both backends. On Immix the
  explicit path never consulted the flag; on Boehm, where `GC_gcollect` is a no-op
  under `GC_disable`, the explicit collect brackets a matched `GC_enable`/
  `GC_disable` around the collection (net-zero on bdwgc's counter).
- **Memory exhaustion while disabled ends in the documented OOM.** On Immix the
  hard `ZAP_GC_HEAP_LIMIT` cap and the raw map-failure path both still abort via
  `zap_oom`; disabling only stops arming the safepoint trigger. Without a cap the
  heap grows until the OS allocation fails, which aborts cleanly — it does not
  deadlock a stop-the-world (disable touches a flag, holds no STW lock).
- **`get_count`** is the Zap analogue of Python's per-generation allocation
  counts: one byte figure, `zap_bytes_since_gc` on Immix / `GC_get_bytes_since_gc`
  on Boehm, reset by every full collection.

**The `threshold` surface (`get_threshold`/`set_threshold`) is intentionally
omitted** in this issue and documented as such. It is deferred to the pacer work
(#721).

## Rationale

The issue asked for a decision on which controls to expose and on their units,
and explicitly allowed documented omissions.

`disable`/`enable`/`isenabled`/`get_count` map cleanly to a tracing collector and
to both Zap backends, so they are exposed with Python-compatible names and
behaviour. A plain flag (not a nesting counter) matches CPython's `gc`, where
`disable()` sets a boolean and nested pairs do not stack. Keeping `gc.collect()`
effective while disabled matches CPython (reference counting aside, an explicit
collection always runs) and bdwgc's own explicit-collection intent.

`threshold` is omitted because it does **not** map, and the acceptance requires
every exposed function to behave the same on both collectors:

- Python's `set_threshold(t0[, t1[, t2]])` is three per-generation *object counts*.
  Zap has no generations and no per-object counting, so the numbers cannot carry
  over.
- Immix has a single *byte* trigger (`zap_gc_threshold`), but it is recomputed
  after every collection by the pacer heuristic (≈2× live, 4 MiB floor), so a
  user-set value would be clobbered on the next cycle unless the pacer itself
  grows a persistent floor — which is #721's job.
- The Boehm backend has no byte trigger at all; its tuning knob is
  `GC_set_free_space_divisor`, a different unit. Exposing a byte `set_threshold`
  that silently means nothing on Boehm would violate "both collectors behave the
  same".

Reusing the Python name with an Immix-only byte unit, today, would bake in a unit
the pacer is about to redefine. Deferring it keeps the name free for #721 to
define once, across both backends, with a persistent-floor implementation.

Alternatives rejected:

- *Expose `set_threshold` now, Immix-only.* Breaks the both-backends requirement
  and would be clobbered by the current pacer recompute.
- *A nesting disable counter (bdwgc's native model).* Diverges from Python's flat
  flag; harder to reason about across coroutines; no caller need demonstrated.
- *Let `gc.collect()` be a no-op while disabled (bdwgc's raw behaviour).* Diverges
  from Python and removes the one escape hatch a latency-sensitive section wants
  (force a collection at a chosen point while automatic collection stays off).

## Consequences

- Four new zero-argument `gc` functions; all are `Stable`. Being zero-argument,
  none needs a `crates/syntax/src/seam_sigs.rs` row or kwargs cases. When #721
  later adds a one-argument `set_threshold`, that setter gets a `seam_sigs.rs` row
  plus `crates/sema/tests/seam_kwargs.rs` cases.
- New backend-agnostic runtime entries `zap_gc_disable`/`zap_gc_enable`/
  `zap_gc_is_enabled`/`zap_gc_bytes_since`. On Immix a `zap_gc_user_disabled` flag
  (read under `zap_heap_mu` at the two allocator trigger sites) gates arming the
  safepoint collection; on Boehm the new `GC_disable`/`GC_enable`/
  `GC_get_bytes_since_gc` calls join the I#888 guarded libgc layer (and the
  runtime-contract test's entry-point list), serialized by a dedicated control
  mutex so bdwgc's disable counter stays balanced.
- The `threshold` names remain unused, reserved for #721.
