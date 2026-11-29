---
title: Zero-copy own matmul floor kernel — read contiguous same-dtype operands and accumulate into the result buffer directly
status: Proposed
issue: 1739
pr:
date: 2026-11-29
domain: runtime
supersedes:
superseded-by:
---

# Zero-copy own matmul floor kernel for `a @ b`

**Status:** Proposed

## Decision

The own blocked+SIMD matmul floor kernels `zap_matmul_f` / `zap_matmul_i` (the
`native` tier of the #904 dispatch, and the path for **all** integer matmul and
for small / `ZAP_ACCEL=native` float) no longer materialize their operands and
result unconditionally. Each operand is read from its backing pointer
(`data + off`) when it is **already the accumulator dtype** (`f64` for the
`double` accumulator, `i64` for the `int64_t` accumulator); the previous
allocate-a-buffer-and-copy-element-by-element path (via `mm_load_*`) is kept only
for a **narrower/mismatched** operand that must promote into the accumulator
(e.g. `f64 @ i32`, `i64 @ i32`, bool/u* operands). The `ikj` SAXPY loop
accumulates **in place** into the freshly-allocated result array's `data` when
the result dtype equals the accumulator (always true for `i64`/`f64` out), so
there is no separate `C` buffer and no element-by-element copy-back; an `f32`
result (accumulator is `double`) keeps a scratch `C` and the narrowing
`arr_store_f` copy-back, because in-place cannot work when the accumulator and
result dtypes differ.

This mirrors the #1735 BLAS change (decisions/runtime/1735-matmul-blas-zero-copy.md)
exactly, on the own-kernel side of the same dispatch. It is sound for the same
reasons: `zap_array_matmul` has already run both operands through
`zap_array_contig` (so each is dense row-major, its only remaining
non-triviality a non-zero `off` from a contiguous view, handled by `+ off`), and
the result array is freshly allocated by `zap_array_new[_nd]` (dense, `off == 0`,
distinct from both operands). Results are **BIT-IDENTICAL** — same `ikj`
accumulation order for every dtype, so no floating-point reassociation and
integers stay exact.

## Rationale

- **It removes redundant work, symmetric with #1735, and on-hardware it is a
  wash-to-small-win — not a speedup to headline.** #1735 removed the same
  per-element `mm_load_*` / `arr_store_*` marshalling from the BLAS tier. The own
  floor has the same wrapper around its `ikj` SAXPY, so the change is the natural
  counterpart. But unlike BLAS, the own floor's cost is dominated by the O(n³)
  SAXPY itself: the eliminated copies are O(n²) (~24 MB/call at n=1024) — a
  fraction of a percent of the compute. Measured on x86_64 (EC2 c7i.xlarge,
  gcc -O2 runtime, OpenBLAS linked; `ZAP_ACCEL=native`), interleaved before/after:
  contiguous f64 `@` is **performance-neutral** (the compiled inner SAXPY is
  byte-identical before/after — gcc -O2 without `-march` emits the same scalar
  loop either way) and `i64 @ i64` sees a **small win** (~3–13% at n=256–1024)
  from dropping the operand/result copies. So the motivation is cleanliness,
  reduced allocation pressure, and consistency with the BLAS tier — not a
  benchmark number.
- **The result copy-back is always removable when dtypes match; the operand copy
  only sometimes.** The result array is allocated by this function; when its dtype
  equals the accumulator (`i64`/`f64` out) the `ikj` loop can `+=` straight into
  `res->data`. An operand may genuinely need conversion (integer or narrower-float
  promoting to the accumulator), so the copy path is retained for
  `dtype != <accumulator dtype>` and is the only thing that still allocates —
  exactly when it must.
- **The one real difference from BLAS: the buffer must still be zeroed.** Unlike
  `cblas_*gemm` with `beta == 0` (a full overwrite), this kernel
  `+=`-accumulates, and both `res->data` and the `zap_buf` scratch are
  `GC_MALLOC_ATOMIC` (never zeroed). The kernel already zeroed `C` before the
  loop; that zero pass is kept and now also covers the in-place `res->data`
  target. So in-place accumulation stays correct.
- **No correctness, ABI, or codegen-gotcha surface change.** Operands are only
  read; `res` is freshly allocated and distinct from both operands, so there is no
  aliasing (even for `x @ x`, where both operand pointers alias each other but not
  the result). No new runtime symbol, `.inc.c` fragment, ZIR `Inst`, or dtype —
  only the body of the existing `ZAP_MATMUL_KERNEL` macro changed, plus an
  accumulator-dtype-code macro argument (as #1735 added for BLAS). Both the direct
  and the copy path converge on the same `ikj` loop, so the accumulation order is
  unchanged.

## Consequences

- A contiguous `f64` `@` at `ZAP_ACCEL=native` performs the same as before (the
  inner SAXPY dominates and is unchanged), and every contiguous exact-integer `@`
  (which never goes to BLAS) is the same or slightly faster from dropping the
  operand/result copies — all with identical results. The win is modest by design;
  this is a hygiene/consistency change, not a hot-loop optimization.
- The promote-and-copy path still runs for a mixed-dtype operand (`f64 @ i32`,
  `i64 @ i32`, `f32 @ i16`, …), so those keep working with the narrower operand
  copied and the wider one read directly.
- A non-zero-offset contiguous operand (a row view `m[i]` fed straight into `@`)
  is read from `data + off`; `tests/golden/array_matmul_own_zerocopy.zap`
  (ZAP_ACCEL=native) exercises the f64 and i64 fast paths, the offset-view
  operand, and the mixed-dtype (`f64 @ i32`, `i64 @ i32`) copy paths, all with
  exact ones/integer products so the result is deterministic whichever kernel
  runs. The existing `array_matmul*` / `array_matmul_dispatch*` goldens keep
  pinning correctness across the dispatch.
- No change to the dispatch policy (#904, D-0181), the accel seam (#912, D-0179),
  or the BLAS hand-off (#1735); this is purely how the own floor tier marshals its
  buffers, symmetric with the BLAS tier.

<!-- Perf follow-up to the own blocked floor kernel (#913, frozen DECISIONS.md
D-0180) and the #904 matmul dispatch (D-0181); sibling of #1735
(decisions/runtime/1735-matmul-blas-zero-copy.md). Kernels in
crates/codegen/src/runtime/array.inc.c. Consistent with the "deferred tuning"
left open in D-0181. -->
