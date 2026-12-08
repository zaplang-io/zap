---
title: complete stacked (N-D) linalg — general matmul broadcasting + remaining batched solvers
status: Locked
issue: 2358
pr:
date: 2026-12-08
domain: stdlib
supersedes:
superseded-by:
---

# Complete stacked (rank > 2) linear algebra

**Status:** Locked

Follow-up to #2140 (decisions/stdlib/2140-linalg-stacked.md), which shipped
equal-rank `@`/`dot`/`matmul` stacks and `det`/`inv` over a stack, and scoped the
rest here. This finishes stacked support to NumPy parity, with one deliberate
exception (`lstsq`).

## Decision

**General matmul broadcasting.** `@` / `dot` / `linalg.matmul` broadcast their
leading ("batch") dims per NumPy's `matmul` rules: unequal leading dims, a 2-D
operand against a stack (`(k, m, m) @ (m, m)`), a size-1 axis stretched against a
larger one, and 1-D promotion (a 1-D `a` is a row, a 1-D `b` a column; the
promoted singleton axis is dropped from the result). The result rank is
`rnd-1` when `a` is 1-D, `lnd-1` when `b` is 1-D, else `max(lnd, rnd)`. A
genuinely non-broadcastable pair still raises a `ValueError` (alignment), as in
NumPy. The 1-D·1-D scalar dot and the pure 1-D/2-D paths are unchanged.

**Stacked `solve`.** `a` is `(…, M, M)` and `b` is a stack of vectors `(…, M)`
when `b.ndim == a.ndim - 1` (result `(…, M)`), else a stack of RHS matrices
`(…, M, K)` (result `(…, M, K)`). The `a`/`b` batch dims broadcast; a single 2-D
`a` may be broadcast against a stacked `b`. This follows **NumPy 2.0 / the Array
API**, where the vector-vs-matrix distinction is `b.ndim == a.ndim - 1`; a lone
1-D `b` against a stack of matrices is rejected (NumPy 2.0 removed that implicit
broadcast), with a clear message.

**Stacked decompositions / eigensolvers / pinv / matrix_power.** `cholesky`,
`qr`, `svd`, `eigvals`, `eig`, `eigh`, `eigvalsh`, `pinv` and `matrix_power`
apply the verified 2-D kernel to each trailing `(M, M)` / `(M, N)` sub-matrix,
one result (or result-tuple member) per matrix, with NumPy's output shapes:
`cholesky`/`eig`-vectors/`eigh`-vectors keep the input rank; `qr` → `Q (…, M, K)`,
`R (…, K, N)`; `svd` → `U (…, M, {M|K})`, `S (…, K)`, `Vt (…, {N|K}, N)`;
`eigvals`/`eig`-values/`eigh`-values/`eigvalsh` → `(…, M)`; `pinv` → `(…, N, M)`;
`matrix_power` → `(…, M, M)` preserving the base dtype policy (integer stacks
stay exact). Each is verified by a readback golden in
`tests/golden/array_linalg.zap`.

**`lstsq` stays 2-D (divergence from the issue's list).** NumPy's `lstsq` is
**not** a stacked/generalized ufunc — it requires a 2-D `a` — and its outputs are
ill-defined under stacking: the effective `rank` and the `residuals` length vary
per matrix (residuals is empty vs length-`K` depending on each slice's rank and
whether it is over-determined), so they cannot form a rectangular stacked array.
Per the workspace rule (match the Python library; when not possible, record a
design decision), `lstsq` keeps 2-D-only behavior and a rank > 2 operand is a
clear compile-time error pointing here. If a batched least-squares is wanted
later it needs its own ragged/variable-shape design.

## Rationale

- **Reuse the verified 2-D kernels.** Every stacked op slices each sub-matrix and
  calls the existing `zap_linalg_*_impl` (LAPACK-backed), so the numerics are the
  already-conformance-tested 2-D ones — only iteration and output-shape wiring are
  new. A shared `zap_linalg_batched_build` driver does the slice/call/copy; the
  multi-output ops get one `_batched` entry per tuple member, like their 2-D
  counterparts.
- **Broadcast matmul is one kernel.** The generalized `zap_array_matmul_batched`
  computes the broadcast batch shape and per-operand strides (0 on a stretched
  axis), subsuming the #2140 equal-rank path (byte-identical for that case) and
  the integer/float own-kernels; it needs no BLAS provider.
- **Dtype-preserving slice.** The per-matrix slice copies raw element bytes of the
  source dtype, so an integer `matrix_power` stack stays exact (as the 2-D path
  does) while the float kernels still read any dtype as `f64`.

## Consequences

- The full NumPy-parity stacked surface is available; result shapes match NumPy.
- `lstsq` on a rank > 2 operand is a compile error (not a silent mis-loop).
- The batched entry points are always compiled (shape validation + a BLAS guard
  that raises `need_provider` on a provider-less build), mirroring the 2-D
  entries; `matrix_power` (non-negative power) needs no provider.

See decisions/stdlib/2140-linalg-stacked.md, decisions/stdlib/2142-linalg-dtype.md,
decisions/stdlib/2150-linalg-products.md.
