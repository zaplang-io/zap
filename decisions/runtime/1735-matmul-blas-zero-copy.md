---
title: Zero-copy BLAS gemm hand-off — pass contiguous f64/f32 operands and the result buffer to dgemm/sgemm directly
status: Proposed
issue: 1735
pr:
date: 2026-11-29
domain: runtime
supersedes:
superseded-by:
---

# Zero-copy BLAS gemm hand-off for `a @ b`

**Status:** Proposed

## Decision

The BLAS matmul kernels `zap_matmul_blas_f64` / `zap_matmul_blas_f32` (the `fast`
tier of the #904 dispatch) no longer materialize their operands and result
unconditionally. Each operand is handed to `cblas_{d,s}gemm` by pointer
(`data + off`) when it is **already the gemm element type** (`f64` for `dgemm`,
`f32` for `sgemm`); the previous allocate-a-buffer-and-copy-element-by-element
path (via `mm_load_f`) is kept only for an operand of a **different** dtype that
must promote to the gemm type (e.g. `f64 @ i32`). The result is written **in
place** into the freshly-allocated result array's `data`, so there is no separate
`C` buffer and no element-by-element copy-back.

This is sound because `zap_array_matmul` has already run both operands through
`zap_array_contig` (so each is dense row-major; its only remaining non-triviality
is a non-zero `off` from a contiguous view, handled by the `+ off`), and the
result array is freshly allocated by `zap_array_new[_nd]` (dense, `off == 0`, and
of exactly the gemm dtype). Results are **unchanged** — same `dgemm`/`sgemm`, same
contraction, same bytes.

## Rationale

- **The copy was the entire gap to NumPy, and it was avoidable.** On-box
  benchmarking (c7i.xlarge, AVX-512, OpenBLAS, 4 threads) for #1735 showed Zap's
  contiguous-`f64` `@` at ~1.5–2.5× NumPy — 41 ms vs 16 ms at n=1024, 203 ms vs
  128 ms at n=2048. The `dgemm` itself was identical to NumPy (a C microbench put
  pure `dgemm` at 16.5 ms @1024 ≈ NumPy's 16.4); the overhead was entirely the
  materialize-in + copy-back wrapper (that same microbench: 30.6 ms @1024 with a
  bulk `memcpy` wrapper, and Zap sat above even that because `mm_load_f` /
  `arr_store_f` are per-element `switch(dtype)` loops the compiler cannot
  vectorize). NumPy is fast precisely because it hands its already-contiguous
  buffer to `dgemm` and copies nothing; matching that is the fix.
- **GC and thread count were ruled out, so this is the right lever.** The scratch
  buffers are `GC_MALLOC_ATOMIC` (`zap_buf`), so they are never scanned;
  `GC_PRINT_STATS` showed zero collections during the run and a 6 GB initial heap
  left the times unchanged, so GC pauses were not the cost. Zap already pins
  OpenBLAS to `zap_maxprocs()` (= NumPy's default), so threads were equal. The
  only remaining difference was the copy.
- **The result copy-back is always removable; the operand copy only sometimes.**
  The result array is allocated by this function and is dense `f64`/`f32` with
  `off == 0`, so `gemm` can target `res->data` directly in every case. An operand,
  by contrast, may genuinely need conversion (integer or narrower-float promoting
  to the gemm type), so the copy path is retained for `a->dtype != dcode` and is
  the only thing that still allocates — exactly when it must.
- **No correctness or ABI change, and no new codegen-gotcha surface.** `dgemm`
  with `beta == 0` fully overwrites the result, so the un-zeroed atomic result
  buffer is fine; the operands are only read; `res` is distinct from both operands
  (freshly allocated), so there is no aliasing. No new runtime symbol, `.inc.c`
  fragment, ZIR `Inst`, or dtype — only the body of an existing kernel macro
  changed, plus a dtype-code macro argument. Integer matmul is untouched (it never
  takes the BLAS path; it stays on the own exact kernel).

## Consequences

- A contiguous `f64`/`f32` `@` that dispatches to BLAS now costs essentially the
  `gemm` alone — closing the ~2× gap to NumPy for the dominant case — with
  identical results.
- The promote-and-copy path still runs for a mixed-dtype operand (`f64 @ i32`,
  `f32 @ i16`, …), so those keep working with one operand copied and the other
  handed over directly.
- A non-zero-offset contiguous operand (a row view `m[i]` fed straight into `@`)
  is read from `data + off`; `tests/golden/array_matmul_blas_zerocopy.zap`
  (ZAP_ACCEL=fast) exercises the f64 and f32 fast paths, the offset-view operand,
  and the mixed-dtype copy path, all with exact ones/integer products so the
  result is deterministic whichever kernel runs and whether or not a provider is
  linked.
- No change to the own blocked floor kernel (#913), the dispatch policy (#904), or
  the accel seam (#912); this is purely how the `fast` tier marshals its buffers.

<!-- Perf follow-up to the #904 matmul dispatch (frozen DECISIONS.md D-0181) and
the #912 accel seam (D-0179); kernels in crates/codegen/src/runtime/array.inc.c.
Consistent with the "deferred tuning" left open in D-0181. -->
