---
title: Pool the register-blocked matmul packing slabs — thread-local reusable scratch
status: Proposed
issue: 2154
pr:
date: 2026-11-29
domain: runtime
supersedes:
superseded-by:
---

# Pool the register-blocked matmul packing slabs

**Status:** Proposed

## Context

The register-blocked f64 matmul floor (#2105, `zap_matmul_f` in
`crates/codegen/src/runtime/array.inc.c`) packs A and B into contiguous panels
before the microkernel runs. #2105 allocated those panels fresh on every `@`
call via `zap_buf` (`GC_MALLOC_ATOMIC`), sized `band_count * (MC*KC + KC*NC)`
doubles (~4 MB at n=1024, 4 bands) — i.e. ~4 MB of transient atomic allocation
on every matmul.

**This is a GC-churn cleanup, not a wall-clock optimization.** #2154 originally
hypothesized that this per-call allocation dominated the ~12 ms gap between the
own floor's end-to-end time (~31 ms/iter, c7i.xlarge, n=1024 f64, 4T) and the
standalone-kernel floor (~19 ms). That was measured on-hardware and **refuted**:
pooling the slabs moves wall time by only ~1% (31.2→30.9 ms 4T; 57.2→56.7 ms 1T),
because the result buffer is already `GC_MALLOC_ATOMIC` (never scanned) and the
real wall-clock cost is elsewhere (per-call worker `pthread_create`/`join` and the
8 MB result-array first-touch — the re-scoped #2154 investigation tracks that).
What pooling *does* buy is removing ~4 MB of transient GC garbage per call and the
associated collection pressure and large-block fragmentation — a benefit a tight
matmul-only microbench cannot see but that matters under real mixed allocation.
The trade is a small, bounded rise in steady-state RSS (the pool is retained at
the largest slab each thread needed). It is also enabling groundwork for a future
persistent worker pool, which needs exactly this orchestrator-owned scratch.

## Decision

Pool the packing scratch in a **thread-local reusable buffer** grown on demand
and reused across calls, instead of allocating per call:

```c
static __thread double *zap_mm_pool;
static __thread size_t  zap_mm_pool_cap; /* doubles */
static double *zap_mm_scratch(size_t need_doubles); /* realloc-grows, never shrinks */
```

The orchestrator requests one slab of `band_count * (packA_sz + packB_sz)`
doubles and slices it into `packA_all` / `packB_all`, exactly as before; only the
source of the slab changes.

Four properties are load-bearing:

1. **Thread-local, no lock, no reentrancy.** `zap_matmul_f` runs the whole matmul
   synchronously on the calling coroutine's OS thread with **no safepoint inside**
   (the raw worker pthreads are joined before return), so the coroutine cannot
   migrate Ms mid-call and the `__thread` pointer it reads is stable for the
   call. Concurrent matmuls on different Ms get independent pools, so there is no
   cross-coroutine race and no hot-path lock. Matmul never calls back into Zap, so
   the pool is never reentered.

2. **Plain malloc/realloc, pointer-free, never a GC concern.** The slabs hold only
   `double` scratch (no GC pointers), so the pool is plain `malloc`/`realloc`
   memory that lives for the thread's lifetime and is never scanned, collected or
   moved — the same treatment the scheduler-infra arrays get (`ZAP_INFRA_ALLOC`).
   This also removes the per-call GC allocation that was the cost. It is **not**
   held as a GC root (nothing to trace), so no TLS-root-scanning assumption is
   relied on.

3. **Grown inside a no-preempt window.** `realloc` takes the libc allocator lock;
   a SIGURG coroutine switch (#172) must not strand it, so the (rare) growth is
   bracketed by `zap_np_begin`/`zap_np_end`. Block sizes (MC/KC/NC) are fixed
   constants and only `band_count` (1..`ZAP_MATMUL_MAX_THREADS`) varies, so after
   warmup the common repeated-shape case reallocs zero times.

4. **GC-safety unchanged (#2004/#2036).** The workers still receive slices of the
   orchestrator-owned slab and allocate nothing; the stop-the-world invariant
   (raw unregistered workers are invisible to the handshake and must not allocate)
   is preserved. Results are bit-identical — the pool changes only where the
   scratch comes from, not what the kernel computes; stale pool content is
   irrelevant because the pack step fully defines every element the microkernel
   reads (tails zero-padded), as it already did.

## Alternatives considered

- **Process-global arena + lock.** One shared arena guarded by a mutex. Rejected:
  a lock on every large matmul for no benefit over per-thread pools, and it would
  serialize concurrent matmuls on different Ms.
- **`GC_MALLOC_UNCOLLECTABLE` / keeping it on the GC heap.** Avoids the race-free
  argument but keeps the allocator on the GC path and, for uncollectable memory,
  adds it to the scanned root set — scanning a multi-MB pointer-free scratch on
  every collection for nothing. Plain malloc is both faster and simpler.
- **Fixed per-worker thread-local block (MC*KC / KC*NC, independent of
  band_count).** Viable, but the current band-sliced single slab keeps the
  orchestrator/worker split and the pack indexing identical to #2105; pooling that
  one slab is the smaller, lower-risk change.

## Scope / follow-ups

f32 and i64 register-blocking and the ARM NEON/SVE microkernels (follow-ups on
#2105 / epic #2007) will reuse this same pool when they land. Investigation:
#2006; RFC: discussion #2077 option 2.
