---
title: gc.stats() reads every byte field from one snapshot; free excludes allocated and reserved memory
status: Accepted
issue: 2080
pr:
date: 2026-11-30
domain: stdlib
supersedes:
superseded-by:
---

# gc.stats() single snapshot and MemStats field definitions

**Status:** Accepted

## Decision

`gc.stats() -> MemStats` fills `heap_bytes`, `live_bytes`, `free_bytes` and
`gc_count` from a **single** runtime reading (one `zap_gc_mem_stats` call, taken
under one heap-lock acquisition), so the four figures describe the same instant.
`coroutines` is a scheduler count read separately.

The `MemStats` byte fields are defined as:

- **`heap_bytes`** — bytes currently mapped from the OS for the heap (small
  blocks, large objects and open-arena regions alike).
- **`live_bytes`** — bytes reachable **as of the last collection**. On the
  precise Immix collector this is the marked lines plus live large objects
  computed by the last sweep; it is `0` until the first collection
  (`gc_count == 0`). Allocations made since that collection, and memory reserved
  by open `with arena(...)` scopes, are **not** counted as live.
- **`free_bytes`** — mapped bytes that nothing claims. On Immix it is
  `heap_bytes` minus `live_bytes`, minus bytes handed to mutators since the last
  collection, minus bytes reserved by open arenas. It therefore **never**
  includes memory that is allocated or reserved; it may slightly under-count
  (since-GC accounting is block-granular and rounds up — the safe direction).
- **`gc_count`** — completed collections.

Hence `heap_bytes >= live_bytes + free_bytes`; the gap is since-collection
allocations and arena reservations.

The two collectors do not define `live_bytes` identically, and that difference
is documented rather than papered over: on the conservative Boehm fallback
`free_bytes` is bdwgc's genuinely-free bytes and `live_bytes` is
`heap_bytes - free_bytes`, which **includes** garbage not yet collected. Arena
objects under Boehm are ordinary GC allocations (live while reachable), so they
are never in `free_bytes` there either. The invariants
`heap_bytes >= live_bytes`, `heap_bytes >= free_bytes` and
`live_bytes + free_bytes <= heap_bytes` hold on both collectors.

## Rationale

The pre-fix lowering built `MemStats` from three separate scalar getters
(`zap_gc_heap_bytes`, `zap_gc_live_bytes`, `zap_gc_free_bytes`), each of which
re-read the heap. Under concurrent allocation or a collection landing between the
reads, `live_bytes + free_bytes` could disagree with `heap_bytes` and `gc_count`
could belong to a different cycle. A single combined runtime call removes the
race by construction.

`free_bytes` was `heap_bytes - live_bytes`, and `live_bytes` is only assigned by
the sweep, so everything allocated before the first collection (and everything
allocated since the last one) was reported as free, and arena regions — mapped
but deliberately skipped by the sweep — were reported as free as well. Counting
since-collection allocation (`zap_bytes_since_gc`) and a new running
`zap_arena_reserved` total as *used* makes `free_bytes` mean "mapped but
unclaimed", which is the only definition under which the documented guarantee
(free never counts allocated or reserved memory) holds.

Alternatives rejected:

- *Make `live_bytes` include since-collection allocations.* That would redefine
  "live" to mean "used", losing the one figure a tracing collector can report
  precisely (reachable-as-of-last-sweep) and still would not fix the race.
- *Walk the free/recycle block lists to compute an exact free figure.* O(blocks)
  under the heap lock on every `gc.stats()` call, for a figure the trigger
  accounting already approximates closely; rejected as cost without a
  correctness gain over the counter-based estimate.
- *A thread-local cached snapshot read by the existing scalar getters.* Unsound
  under the M:N scheduler — a coroutine can migrate OS threads between the
  snapshot and a getter read. Four out-params filled on the coroutine's own
  stack in one call is migration-safe.

## Consequences

- One new backend-agnostic runtime entry `zap_gc_mem_stats(heap, live, free,
  gc_count)`; the three scalar `zap_gc_*_bytes` getters are removed (they encoded
  the buggy per-field re-read). The two-field `zap_gc_stats` stays for the
  SIGUSR1 handler and the coroutine dump, which already read it in one call.
- A `zap_arena_reserved` counter is maintained alongside every `ZapArena->reserved`
  change (Immix only); it is pure accounting and does not affect allocation.
- `MemStats` field semantics are now a documented contract; tests assert
  relations between fields, never exact byte counts (which are
  allocation-dependent and differ by collector).
- Richer telemetry (pause time, allocation/reclamation rates, pacer state) is out
  of scope and tracked with the pacer work in #721; any new `MemStats` fields
  land there. The GC accounting this decision touches lives in the Immix runtime
  (`crates/codegen/src/runtime/gc.inc.c`) and the Boehm wrapper
  (`crates/codegen/src/zaprt.c`).
