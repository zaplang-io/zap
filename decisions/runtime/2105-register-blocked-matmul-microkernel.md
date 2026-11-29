---
title: Register-blocked f64 matmul floor microkernel — GEBP with packed panels, multiversioned AVX-512
status: Proposed
issue: 2105
pr:
date: 2026-11-29
domain: runtime
supersedes:
superseded-by:
---

# Register-blocked f64 matmul floor microkernel

**Status:** Proposed

## Decision

The own f64 matmul floor (`zap_matmul_f` in
`crates/codegen/src/runtime/array.inc.c` — the `native` tier of the #904
dispatch, the fallback when no BLAS provider is linked, and the path f32 output
also routes through) is de-templated out of `ZAP_MATMUL_KERNEL` and replaced with
a **register-blocked GEBP microkernel**: an 8×8 C tile held resident in AVX-512
`zmm` registers across the whole `k` reduction, fed from **packed** A (MR-tall)
and B (NR-wide) panels, with three-level cache blocking (MC/KC/NC) and software
prefetch on the streamed B panel. `i64` stays on the scalar `ikj` macro.

This closes the gap the #2006 investigation characterized: the scalar `ikj` band
loads+stores the C accumulator every `k` step (≈24× the L1 misses of a blocked
kernel, IPC ≈1.0, 256-bit-only), i.e. memory-bound. Holding C in registers across
`k` makes it compute-bound. On-hardware (c7i.xlarge, n=1024 f64): the own floor
goes from ~500 ms (naive-compiled-loop class) to ~34 ms end-to-end (4 vCPU,
threaded) — ~14× — with no BLAS dependency, landing ~2× NumPy.

Four properties are load-bearing:

1. **Multiversioned, not a global flag (#944).** The AVX-512 microkernel carries
   `__attribute__((target("avx512f")))` and a `_mvsimd_` name — the name marks it
   for the I#841 `strip_target_attrs_bitcode` exemption so LTO keeps the
   `+avx512f` attribute (else the backend cannot legalize the AVX-512 ops the
   bitcode carries; the #845 broken-LTO failure). Dispatch reads the shared
   `cpu_features` detector (`zap_cpu_has(ZAP_CPU_X86_AVX512F)`, #943). The runtime
   TU stays `-O2` with no `-march`; only the one function gets the ISA. A CPU
   without AVX-512, a product below the size gate (`m*n*kk < 64³`), and every
   non-x86 arch fall back to the **identical scalar `ikj` band**.

2. **FMA.** The microkernel fuses (`vfmadd`, one rounding) and edge tiles use
   `__builtin_fma` (one rounding), matching NumPy/BLAS. This changes x86
   float-matmul results versus the old two-rounding scalar floor — a deliberate,
   maintainer-approved trade. ARM's scalar floor already contracts to `fmadd`
   under the default `-ffp-contract=fast`, so it is unaffected. (A true
   bit-identical x86 path would need `-ffp-contract=off` on the kernel and is
   ~29% slower — #2006; FMA was chosen.) Per-cell `k` order stays strictly
   increasing within and across KC panels, so there is **no reassociation** —
   only the fuse changes, and only on x86.

3. **Composes with the #2004/#2036 threaded floor, GC-safety preserved.** The
   register-blocked kernel needs packed A/B scratch, but the #2036 worker pthreads
   are raw/unregistered and must allocate nothing (they are invisible to the
   stop-the-world handshake). So the **orchestrator** — the registered calling
   thread — allocates one packA+packB slab per band before spawning and passes
   each worker its slice; the workers (and the bands) allocate nothing. Buffers
   are `GC_MALLOC_ATOMIC` (never scanned; not moved while the ACTIVE caller blocks
   any collection), exactly as the scalar floor.

4. **Exact remainders.** Full MR×NR tiles go through the AVX-512 microkernel;
   boundary tiles (`m`/`n` not a multiple of 8) through a scalar `__builtin_fma`
   edge path reading the same packed panels — each tile consistently one or the
   other for all its KC panels, so a cell is never a mix of fused and unfused.

## Scope / follow-ups

f32 and i64 register-blocking, ARM NEON/SVE microkernels, and pooling the packing
slabs (the per-call `GC_MALLOC_ATOMIC` of result+panels is the current end-to-end
overhead) are follow-up increments on #2105. RFC: discussion #2077 option 2;
investigation: #2006.
