---
title: linalg matrix/tensor products, tensorsolve/tensorinv, and a bounded einsum
status: Locked
issue: 2150
pr:
date: 2026-12-08
domain: stdlib
supersedes:
superseded-by:
---

# `linalg` products and `einsum`

**Status:** Locked

## Decision

Add the `numpy.linalg` matrix/tensor products and solvers under the **`linalg`**
namespace (not as top-level builtins): `matmul`, `outer`, `vecdot`, `tensordot`,
`multi_dot`, `cross`, `matrix_transpose`, `tensorsolve`, `tensorinv`, plus the
top-level NumPy products `vdot`, `inner`, `kron`. `einsum` **is in scope** as a
bounded engine. Results are `f64` (the #2142 policy), except `matrix_transpose`,
which preserves the input dtype (it only rearranges elements).

Reuse over re-implementation:

- `matmul(x1, x2)` is `x1 @ x2` (the existing NEP-50-promoted matmul kernel,
  with the #1719 complex guard); `tensordot(a, b, axes=1)` and `multi_dot` fold
  onto the same `@`. `tensordot(a, b, axes=2)` is the full contraction (flattened
  dot). `multi_dot([A, B, C, …])` requires a **list literal** (folded left).
- `inner` / `vecdot` dispatch by rank: 1-D operands reduce to a scalar dot; 2-D
  operands use dedicated row/pair kernels.
- `tensorsolve` / `tensorinv` reshape to a square 2-D matrix and reuse
  `solve` / `inv`.

## einsum — scope (bounded)

`einsum(subscripts, a[, b])` supports **one or two operands**, lowercase index
letters `a`–`z`, an explicit `->` output or NumPy's implicit output (indices
appearing exactly once, alphabetical), over 1-D / 2-D operands. It covers the
common forms — transpose (`"ij->ji"`), trace (`"ii->"`), sum (`"ij->"`), diagonal,
matmul (`"ij,jk->ik"`), inner/outer — by contracting with an index odometer. The
output's rank is a compile-time property of the spec string, so the subscripts
must be a **string literal** (the static result type follows it). **Not** in
scope (a recorded follow-up if demand arises): three-or-more operands, the
ellipsis `...`, broadcasting, and operands of rank above 2. `tensordot` is
likewise limited to `axes ∈ {1, 2}`.

## Rationale

- **Namespace: `linalg`.** The design question asked where `vdot`/`inner`/`kron`
  live. NumPy exposes them at the top level, but Zap already groups the linear
  algebra surface under `import linalg`, and adding bare builtins would pollute
  the global namespace and risk collisions. Keeping every product in `linalg`
  (`linalg.vdot`, `linalg.kron`, …) is one obvious import, consistent with the
  rest of the module.

- **einsum in scope, but bounded.** The maintainer asked to include `einsum`.
  The common single-/two-operand contractions cover the overwhelming majority of
  real uses and are a self-contained odometer; the full generality (ellipsis,
  N operands, broadcasting, N-D) is a large sub-language whose output shaping and
  verification cost far exceed its marginal value here. Bounding it — and tying
  the result rank to a literal spec — keeps it statically typed and testable now,
  with a clear extension path. The bound is recorded here rather than left
  implicit.

- **Reuse `@`.** `matmul` / `tensordot(1)` / `multi_dot` are exactly repeated
  matrix multiplies; synthesizing the `@` expression reuses the promotion, the
  complex guard and the shape logic rather than duplicating a second matmul.

## Consequences

- `linalg.{matmul,outer,vecdot,tensordot,multi_dot,cross,matrix_transpose,vdot,
  inner,kron,tensorsolve,tensorinv,einsum}` are available, f64 (transpose keeps
  its dtype), rejecting a complex operand (#938) and a non-array operand (#2133).
- `tensordot` beyond `axes ∈ {1,2}`, and `einsum` beyond two 1-D/2-D operands
  without ellipsis/broadcasting, raise a clear compile-time error naming the
  limit. Stacked (N-D) products are the #2140 work.

See decisions/stdlib/2142-linalg-dtype.md (f64 policy), SPEC §15 (linalg).
