---
title: linalg result dtype — integer matrix_power is exact; f32 widens to f64
status: Locked
issue: 2142
pr:
date: 2026-12-08
domain: stdlib
supersedes:
superseded-by:
---

# `linalg` result dtype policy

**Status:** Locked

## Decision

Two rules, one per part of #2142:

1. **`matrix_power` of an integer matrix keeps that integer dtype and is exact.**
   For an integer base `array[iN]` / `array[uN]` the result dtype is that same
   integer dtype, computed with exact integer matmul (the width-stable wrapping
   integer semantics of #1654), so `matrix_power(array[i64]([[3,0],[0,1]]), 34)`
   yields the exact `16677181699666569` instead of `16677181699666568` (the old
   f64 intermediate lost the low bits). A **negative** power of an integer matrix
   is not representable as an integer, so it raises `LinAlgError` with a message
   telling the caller to cast to a float matrix first. A float base computes in
   f64 (see rule 2). This matches NumPy for `p >= 0` (NumPy returns an integer
   array); it diverges only for `p < 0`, where NumPy silently returns a float
   array — which a statically-typed result cannot do based on a runtime sign, so
   Zap raises instead of changing the declared element type at runtime.

2. **Every other `linalg` result is f64; an `f32` input is widened to f64.** The
   LAPACK-backed functions (`solve`, `inv`, `det`, `cholesky`, `qr`, `svd`,
   `eig*`, `lstsq`, `pinv`, `norm`) compute in double precision and return f64
   even for `array[f32]` input, and `matrix_power` of a float matrix is f64. This
   is recorded as a **permanent** decision, not a follow-up.

## Rationale

- **Integer exactness is the actual bug.** #2142's headline is a silent
  wrong-result: an integer matrix power computed in `double` loses precision past
  2^53. Integer matmul is already exact and available (the own-floor integer
  kernel), so threading the base's dtype through `matrix_power` fixes it with no
  new numerics. The dtype is known at lowering (`Ty::Array(dtype, 2)`), so the
  static result type follows it.

- **Negative integer power raises, rather than widening.** NumPy's `p < 0`
  integer result is a float array; under Zap's static typing the element type is
  fixed at lowering and cannot depend on the runtime sign of `p`. Raising
  `LinAlgError` is the honest choice: it never returns a wrong-typed or
  silently-widened result, and the caller opts into floats explicitly
  (`matrix_power(a.astype(f64), -1)`), which is clear at the call site.

- **f32 → f64 widening, made permanent.** Implementing single-precision results
  would mean duplicating every kernel on the LAPACK `s*` routines (`sgesv`,
  `sgetrf`, `sgetri`, `spotrf`, `sgeqrf`, `sorgqr`, `sgesdd`, `sgeev`, `ssyevd`,
  `sgelsd`) and a parallel own-f32 path — a large surface for a marginal benefit:
  f64 results for f32 input are numerically correct, only wider in memory and not
  bit-identical to NumPy's f32. D-0183 listed f32 precision as a "follow-up"; this
  decision closes that follow-up as *won't-do*, so the surface is bounded and the
  expectation is documented rather than left open. (Element-wise array ops and
  `@`/`dot` keep their own dtype — this decision is about the LAPACK-backed
  `linalg` surface only.)

## Consequences

- `matrix_power(int_matrix, p)` returns an integer array (`p >= 0`), exact up to
  the integer width's wrapping; `p < 0` raises `LinAlgError`.
- `array[f32]` into any LAPACK-backed `linalg` function returns `array[f64]`.
  Callers who need f32 throughput must stay in the element-wise surface or cast
  the result back; this will not change without a new decision superseding this.

See also decisions/lang/1654-width-stable-int-semantics.md (integer wrapping),
decisions/stdlib/2139-linalg-error.md (`LinAlgError`), and SPEC §15 (linalg).
