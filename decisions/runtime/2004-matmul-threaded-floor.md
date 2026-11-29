---
title: Threaded own matmul floor kernel — parallelize the output-row loop across a GC-safe joined worker pool
status: Proposed
issue: 2004
pr:
date: 2026-11-29
domain: runtime
supersedes:
superseded-by:
---

# Threaded own matmul floor kernel for `a @ b`

**Status:** Proposed

## Decision

The own blocked+SIMD matmul floor kernels `zap_matmul_f` / `zap_matmul_i`
(crates/codegen/src/runtime/array.inc.c — the `native` tier of the #904 dispatch,
the path for **all** integer matmul, and the fallback when no BLAS provider is
linked) now parallelize the **output-row (`i`) loop** across a small pool of
worker threads when the product is large enough. Each worker owns a disjoint,
contiguous band of output rows `[i0, i1)` and runs the **identical** `ikj` SAXPY
over the pre-allocated buffers; the bands are **joined before the kernel
returns**.

Two properties are load-bearing and non-negotiable:

1. **Only the `i` loop is split — never the `k` reduction.** Each output row
   depends on all of `A[i]` and all of `B`, never on another row of the result
   `C`, so the rows are embarrassingly parallel and the bands never share a write.
   The per-cell contraction keeps its exact increasing-`t` order inside a band, so
   the results are **BIT-IDENTICAL** for float (no reassociation) and **EXACT**
   for integer — unchanged from the serial floor and from the #913 scalar
   reference the #913/#1739 goldens pin. (This is the opposite choice from the
   BLAS tier, which packs and reassociates and therefore only matches within fp
   tolerance; the own floor is the tier that must stay bit-exact.)

2. **A bespoke GC-safe joined pool, not OpenMP.** The worker threads are raw
   `pthread_create`/`pthread_join` (not the `zap_gc_pthread_*` wrappers). They do
   pure arithmetic over buffers that already exist, allocate nothing, never call
   `zap_mutator_register`, and never poll a safepoint, so they are **invisible to
   the cooperative stop-the-world handshake**: `zap_collect_now` only waits on
   registered mutators, and `zap_safepoint` early-returns for a thread whose
   `zap_self` is `NULL`.

Worker count honors `zap_maxprocs()` (the same CPU budget the BLAS hand-off pins
OpenBLAS to — #905/D-0176), clamped to the row count `m` and to a fixed
`ZAP_MATMUL_MAX_THREADS` (64, bounding the on-stack per-call arrays). A FLOP size
gate `ZAP_MATMUL_THREAD_FLOOR` (`64*64*64`, mirroring `ZAP_MATMUL_BLAS_FLOOR`)
keeps small products serial. A failed `pthread_create` degrades gracefully: that
band is computed inline, so the result is always complete. There is **no surface
or semantic change** — no new runtime symbol, `.inc.c` fragment, ZIR `Inst`, or
dtype; only the body of the existing `ZAP_MATMUL_KERNEL` macro grew a band
function, a per-suffix worker arg struct, and the spawn/join driver.

## Rationale

- **Threads are the biggest cheap win for the own floor.** On-hardware (EC2
  c7i.xlarge, 4 vCPU, AVX-512; a faithful C microbench of the kernel's `ikj`
  SAXPY, n=1024 f64, min-of-5), 4 threads over the `i` loop took **~434 ms →
  ~198 ms (2.19x)** with bit-identical output. It composes with vectorization
  (the #904 epic's separate vectorization sub); the own floor still hands large
  float off to BLAS (#1735) where a provider is linked, but integer matmul and
  the `ZAP_ACCEL=native` / no-provider float paths never do, and they are exactly
  what this speeds up.

- **The `i`-loop split is the only split that preserves bit-identity.** Splitting
  or reducing over `k` would reassociate the contraction and change float results
  (and is pointless for the own floor, whose whole job is to be the exact tier).
  Per-row bands keep each cell's accumulation serial and in order, so the results
  are provably unchanged — the existing `array_matmul*` / `array_matmul_dispatch*`
  / floor-contract goldens keep passing byte-for-byte, under any worker count.

- **Why a bespoke pool and not OpenMP — the GC interaction is the whole point.**
  Zap's collectors (precise Immix by default, conservative Boehm in the CI
  matrix) are coordinated through safepoints and a stop-the-world handshake over
  *registered* mutator threads. An independent OpenMP runtime would add threads
  the Zap scheduler and GC know nothing about, with their own lifecycle. Instead
  the workers are deliberately GC-invisible and the parallel region is a de-facto
  no-GC window — the same invariant the serial runtime C already relies on (the
  runtime's C routines hold unrooted temporaries and never poll a safepoint):

  - The **calling coroutine stays `ACTIVE`** across the spawn/join — runtime C has
    no safepoints and this kernel does not mark the caller `BLOCKED`. So a
    collection requested on another thread while the bands run blocks in
    `zap_collect_now`'s "wait until no other mutator is `ACTIVE`" loop and
    **never reaches the mark/sweep (or Immix evacuation)** that could move
    `A`/`B`/`C` out from under a worker. Collection is merely *deferred* until the
    kernel returns and the caller parks at its next safepoint. No deadlock: the
    workers depend on nothing the collector holds (no allocation, no lock), so the
    join always completes and the caller then parks.
  - The **workers are unregistered**, so the collector does not wait for them
    (which would otherwise hang, since they never reach a safepoint).
  - The operands/result and the `GC_MALLOC_ATOMIC` scratch buffers are kept live
    by the `ACTIVE` caller's roots (`res` on the compiled shadow stack under
    Immix; the caller's C frame scanned conservatively under Boehm). They survive
    the kernel because no collection runs mid-kernel — unchanged from the serial
    kernel, which already holds its scratch only in C locals. Under Boehm the
    unregistered workers simply keep running during a (non-moving) mark; the data
    is never relocated, so concurrent reads/writes of reachable payload are safe.

- **Size gate and worker-count cap mirror the existing dispatch.** Thread
  spawn/join regresses tiny products (the #1739 own-kernel notes measured the
  spawn cost swamping sub-millisecond matmuls), so `ZAP_MATMUL_THREAD_FLOOR`
  keeps them serial, exactly as `ZAP_MATMUL_BLAS_FLOOR` gates the BLAS hand-off.
  Honoring `zap_maxprocs()` means a container CPU limit (cgroup/affinity, #905)
  caps the pool the same way it caps the scheduler and OpenBLAS. The floor and
  cap are conservative, jitter-safe defaults, tunable after broader 1/4/32-core
  benchmarking (not an API promise), like the BLAS floor.

## Consequences

- An above-floor own-kernel `@` (every large integer product; large float at
  `ZAP_ACCEL=native` or in a no-BLAS build) now uses up to `zap_maxprocs()` cores
  with **bit-identical / exact** results. Below the floor, and when `m` is 1
  (vector forms, single-row views), it stays serial — no regression on small or
  degenerate shapes.
- Results are unchanged everywhere: the per-cell accumulation order is identical,
  so the full `array_matmul*` golden/conformance corpus passes byte-for-byte.
  `tests/golden/array_matmul_threaded.zap` (`.env`: `MAXPROCS=4`,
  `ZAP_ACCEL=native`) exercises the threaded path across square, non-square,
  mixed-dtype (copy path), and `m < workers` shapes above the floor, and the
  serial path just below the floor and for the `n=1` / `m=1` offset-view vector
  forms — all with exact ones/integer products so the output is deterministic
  whichever path runs and whatever the worker count. The suite runs under both
  the Immix and Boehm collectors in CI.
- No change to the dispatch policy (#904, D-0181), the accel seam (#912, D-0179),
  the BLAS hand-off (#1735), or the zero-copy marshalling (#1739). This is purely
  how the own floor tier *executes* its `ikj` loop; both the serial and threaded
  paths call the same band function.
- GC pause latency can rise by at most one own-kernel matmul duration when a
  collection is requested exactly while a large own-kernel `@` runs (the caller
  is `ACTIVE` and the collector waits for it). This is bounded, allocation-free
  compute — the standard "VM-pinned native region" trade — and only affects the
  own floor, not the BLAS tier (which parks the caller inside the provider).

<!-- Perf sub of the own-matmul-performance epic #2007; builds on the own blocked
floor kernel (#913, frozen DECISIONS.md D-0180), the #904 matmul dispatch
(D-0181), and the zero-copy marshalling (#1739,
decisions/runtime/1739-matmul-own-zero-copy.md). Kernels in
crates/codegen/src/runtime/array.inc.c; GC handshake in
crates/codegen/src/runtime/gc.inc.c; CPU budget `zap_maxprocs` in
crates/codegen/src/zaprt.c. Coordinates with the light-concurrency model #665.
Sibling subs #2005 (vectorization) and #2006 (asm) are out of scope. -->
