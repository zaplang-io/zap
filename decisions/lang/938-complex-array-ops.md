---
title: Complex array equality, prod/mean/axis reductions, and @/dot complete the array[complex] surface
status: Accepted
issue: 938
pr:
date: 2026-12-09
domain: lang
supersedes:
superseded-by:
---

# Complex array equality, `prod`/`mean`/axis reductions, and `@`/`dot`

**Status:** Accepted

Completes issue #938 (epic #512, D-0185). The `array[complex]` dtype
(`Dtype::Complex`) and `linalg.eig` shipped earlier (D-0188, PR #942); #1719 and
#1721 deferred the remaining element-wise/reduction/matmul kernels to #938 as
compile-time stopgaps. This adds those kernels and lifts the stopgaps, reusing the
existing complex-array machinery (`zap_cx_load`/`zap_cx_store`, `zap_array_contig`).

## Decision

On `array[complex]` the following now compute (previously rejected at lowering):

- **`==` / `!=`** → `array[bool]`, element-wise exact equality of both lanes
  (NumPy complex `==` semantics; a `nan` lane compares unequal). `zap_array_ceq`
  (array⊗array) / `zap_array_ceq_scalar` (array⊗scalar, real or complex, either
  side). Equal shapes only — a dim-stretch raises a catchable `ValueError`, exactly
  as the complex element-wise arithmetic kernels (`zap_array_cbinop`) do; complex
  broadcasting remains a follow-up.
- **Full `prod` / `mean`** → a scalar `complex` (`zap_array_prod_complex` start
  `1+0i`; `zap_array_mean_complex` = sum / count, an empty array yielding `nan`
  lanes, matching NumPy).
- **Axis `sum` / `prod` / `mean`** (`axis=`) → an `array[complex]` of rank n−1
  (`zap_array_reduce_axis` and `zap_array_mean_axis` gained a `DTYPE_COMPLEX` case;
  a complex `mean(axis=)` keeps the complex dtype, not the f64 real-mean dtype).
- **`@` / `dot`** — 1-D·1-D → a scalar `complex` (`zap_array_dotc`, the ordinary
  complex dot with **no** conjugation, matching `numpy.dot` / `@`; `vdot` is not
  exposed); 2-D and mixed-rank (≤ 2) → `array[complex]` via `zap_array_matmul` with
  the complex dtype code (a plain own `zap_matmul_c` triple loop — no `zgemm` BLAS
  path). `Dtype::promote` makes either operand being complex collapse to `Complex`,
  so complex@real and real@complex take the same path (the `eig` invariant test
  relies on real `A @ v`).

**Permanent rejections (unchanged):** ordering `< <= > >=` and `min`/`max` on a
complex array stay compile-time errors — Zap's complex type has no ordering, as
`sort`/`argsort` already reject. **Still deferred:** stacked (rank > 2) complex
`@`/`dot` (the batched driver has no complex kernel) — a clean lowering error, a
follow-up under #938.

These are built-in operators / intrinsic value methods, not module-qualified seam
free functions, so — as D-0185/#2153 recorded for `.angle(deg=)` and the array
reduction methods — none takes a `seam_sigs.rs` row or a `seam_kwargs.rs` case.

## Rationale

- **Reuse the proven complex machinery.** Every new kernel reads/writes through the
  same `zap_cx_load`/`zap_cx_store` + `zap_array_contig` the shipped complex ops use,
  so the (re, im) layout and GC story are unchanged; only the op is new. The matmul
  own kernel mirrors the integer own-floor, so a complex `@` needs no numeric
  review beyond the complex multiply.
- **No BLAS for complex.** `zgemm` would duplicate the float BLAS seam for a dtype
  whose own kernel is always correct; the float-only BLAS dispatch is untouched.
  (Complex `@` conservatively sets the same `BackendUse::blas` flag as integer
  matmul already does — over-linking a provider, never a correctness miss.)
- **Equal-shape (not broadcast) complex compare/arith** keeps the stopgap-era
  invariant that complex ops either match shapes or raise, deferring a full complex
  broadcast kernel; the mask result still feeds boolean-mask indexing.
- **The `eig` eigenvector invariant is now expressible.** `numpy.linalg.eig`
  guarantees `a @ v[:, j] == w[j] · v[:, j]`; with complex `@` this is checked
  in-language (to fp tolerance) in the conformance suite. The CPython diff harness
  (tests/diff) can **not** host it — `import linalg` / `array[complex]` are outside
  the Zap∩Python shared subset the harness derives its oracle from (tests/diff
  README) — so the invariant and the eigenvalue set are pinned in the conformance
  golden against NumPy-derived expectations instead, the harness the rest of the
  `linalg` surface already uses.

## Consequences

- New runtime symbols (all in codegen `declare_rt`): `zap_array_prod_complex`,
  `zap_array_mean_complex`, `zap_array_ceq`, `zap_array_ceq_scalar`,
  `zap_array_dotc`. `zap_matmul_c` is internal to the array runtime fragment.
  `zap_array_ceq` / `zap_array_dotc` / the complex `zap_array_matmul` raise on a
  shape mismatch, so the lowering routes them through `throwing_call`;
  `zap_array_ceq_scalar` cannot raise (array vs scalar) and is a plain call.
- Every `Dtype` match site that a complex reduction/compare/matmul reaches now has
  a `DTYPE_COMPLEX` arm (`zap_array_reduce_axis`, `zap_array_mean_axis`,
  `zap_array_matmul`); the permanent `min`/`max`/ordering rejections keep complex
  out of the real-kernel paths.
- Behaviour change on the pre-1.0 Experimental complex-array surface (#938); SPEC
  §15 documents the new ops and the equal-shape / no-conjugation / no-ordering
  rules, and the walled-garden lowering tests
  (`array_complex_op_guards_1721.rs`, `array_matmul_complex_guard_1719.rs`) now pin
  the divided contract (supported ops lower to the complex kernel; ordering/min/max
  stay rejected; stacked complex matmul stays rejected).

See decisions/lang/1719-complex-matmul-reject.md,
decisions/lang/1721-complex-array-op-guards.md, decisions/lang/2153-complex-parts.md,
decisions/stdlib/2142-linalg-dtype.md (the `eig` f64/complex result policy), SPEC §15.
