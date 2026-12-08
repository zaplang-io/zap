---
title: stacked (N-D) matmul and batched det/inv; remaining stacked solvers scoped out
status: Locked
issue: 2140
pr:
date: 2026-12-08
domain: stdlib
supersedes:
superseded-by:
---

# Stacked (rank > 2) linear algebra

**Status:** Locked

## Decision

Add stacked (batched) support for the most-used operations, with NumPy's result
shapes, and scope the remainder as a tracked follow-up:

**Implemented now:**

- **`@` / `dot` / `linalg.matmul` over equal-rank N-D stacks.** Two operands of
  the same rank `N > 2` with matching leading dims multiply on their last two
  axes, giving a `(leading…, m, n)` result — e.g. `a @ a` for `a` of shape
  `(2, 1, 1)` yields `(2, 1, 1)`. Integer stacks stay exact; float stacks use the
  double path. The rank-gated plain-matmul path is unchanged for 1-D/2-D.
- **`linalg.det` over a stack** `(…, n, n)` returns an array of determinants
  shaped like the leading dims (a scalar is still returned for a 2-D matrix).
- **`linalg.inv` over a stack** returns the stacked inverses, same shape.

**Scoped out (follow-up, tracked):**

- **General matmul broadcasting** — unequal leading dims, or a 2-D operand
  broadcast against a stack (`(k, m, m) @ (m, m)`). Rejected with a clear
  compile-time message pointing here.
- **Stacked `solve` broadcasting and stacked `cholesky` / `qr` / `svd` / `eig*` /
  `pinv` / `lstsq` / `matrix_power`.** These follow the same per-batch loop over
  the existing 2-D kernels, but each needs its own result-shape wiring and a
  readback golden; they are deferred to keep this already-large PR verifiable.

## Rationale

- **Cover the issue's two concrete examples first.** #2140 cites exactly `a @ a`
  on a rank-3 stack (previously a `ZAP6001`) and `det` of a stack returning an
  array. Both are implemented and box-verified against NumPy, so the headline
  regressions are fixed.
- **Equal-rank matmul, not full broadcasting.** Equal-rank stacking is the common
  case and needs no shape-broadcast machinery; general leading-dim broadcasting
  is a separable, larger piece of the array core. Bounding it keeps the batched
  matmul statically typed (result rank == operand rank) and testable now.
- **Per-batch loop reuses the 2-D kernels.** `det`/`inv` over a stack slice each
  `(n, n)` sub-matrix and call the existing LAPACK-backed impl, so the numerics
  are the already-verified 2-D ones — no new numerical code, only iteration.

## Consequences

- `a @ a`, `linalg.matmul`, `linalg.det`, `linalg.inv` accept equal-rank N-D
  stacks; result shapes match NumPy. A non-broadcastable or unequal-rank matmul,
  and the not-yet-stacked solvers on rank > 2 input, raise a clear error naming
  the limit.
- The remaining stacked operations and general broadcasting are tracked as a
  follow-up (referenced in the PR); the mechanism (per-batch loop + shape wiring)
  is established here.

See decisions/stdlib/2150-linalg-products.md, decisions/lang/1654-width-stable-int-semantics.md
(exact integer matmul), and SPEC §15 (linalg).
