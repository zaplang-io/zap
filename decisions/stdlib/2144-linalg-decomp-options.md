---
title: svd defaults to full_matrices=True; decomposition options (upper/UPLO/compute_uv/hermitian/qr modes)
status: Locked
issue: 2144
pr:
date: 2026-12-08
domain: stdlib
supersedes:
superseded-by:
---

# `svd` full-matrices default and decomposition options

**Status:** Locked

## Decision

**`linalg.svd` now defaults to `full_matrices=True`, matching NumPy** (reversing
D-0184's reduced default). For an `(m, n)` input the default returns `U (m, m)`,
`S (k,)`, `Vt (n, n)` with `k = min(m, n)`; `svd(a, full_matrices=False)` returns
the reduced `U (m, k)`, `Vt (k, n)`. Square inputs are unaffected (full and
reduced coincide), so only rectangular callers see a shape change.

Decomposition options added (NumPy names), with `seam_sigs.rs` rows and
`seam_kwargs.rs` cases:

- `cholesky(a, *, upper=False)` — `upper=True` returns the upper factor
  `U = Lᵀ` (`A = Uᵀ U`) via `dpotrf("U")`.
- `eigh(a, UPLO="L")`, `eigvalsh(a, UPLO="L")` — `UPLO="U"` reads the upper
  triangle. The string is passed to the runtime, which reads its first byte, so
  it works as a positional literal or a keyword.
- `svd(a, full_matrices=True, compute_uv=True, hermitian=False)` — `full_matrices`
  as above.

Two `svd` options are **recorded rejections** (the issue's "Done when" admits
"each rejection is a recorded decision"), each pointing at an existing function:

- **`svd(compute_uv=False)` → use `linalg.svdvals(x)`.** `compute_uv` changes the
  *number* of results (a bare singular-values array vs the `(U, S, Vt)` tuple),
  which a statically-typed result cannot do from a runtime value; and
  `svdvals` (#2148) already returns exactly the singular values. So `compute_uv`
  must be a literal, and `False` is rejected in sema with a message naming
  `svdvals`.
- **`svd(hermitian=True)` → use `linalg.eigh`.** The symmetric fast path (an
  eigendecomposition dressed as an SVD, with sign/order bookkeeping on `U`/`Vt`)
  is deferred; `eigh` already gives the eigen-decomposition a symmetric caller
  wants. Rejected in sema.

- **`qr(mode=...)` beyond the default reduced** (`"complete"`, `"r"`, `"raw"`)
  is deferred. `qr` keeps NumPy's `mode="reduced"` default. (A follow-up may add
  `"complete"`/`"r"`; `"raw"` exposes raw Householder reflectors and is rarely
  used.)

## Rationale

- **full_matrices default: parity over the D-0184 status quo.** The epic exists
  to match `numpy.linalg`; D-0184 chose reduced before parity was the goal, and a
  rectangular `U, S, Vt = svd(A)` silently gave thin shapes where NumPy gives the
  full orthonormal bases — a porting hazard. Square callers (the common case) are
  unaffected, nothing is lost (`full_matrices=False` recovers reduced), and the
  extra columns of `U` / rows of `Vt` are exactly what null-space / range-basis
  code needs. Decided with the maintainer.

- **Runtime flags vs literals.** `full_matrices` and `upper` only change result
  *dimensions* (rank is unchanged), so they are ordinary runtime `i64` flags that
  survive the seam keyword-materialization path. `UPLO` is passed as a string the
  runtime reads (same reason). `compute_uv` changes result *arity*, which a static
  type cannot take from a runtime value — hence literal-only, and `False`
  redirected to `svdvals` rather than special-casing a literal through the
  keyword-materialization path.

## Consequences

- **Behaviour change:** `svd` of a non-square matrix returns full `U`/`Vt` by
  default. Recorded in STABILITY.md; existing reduced-shape callers pass
  `full_matrices=False`. The square svd conformance fixture is unchanged.
- `cholesky(upper=True)`, `eigh`/`eigvalsh(UPLO="U")` are available.
- `svd(compute_uv=False)` and `svd(hermitian=True)` raise a `ZAP4024` at check
  time naming the function to use instead; `qr` modes other than reduced are not
  yet accepted.

Supersedes D-0184's reduced-svd default. See decisions/stdlib/2148 (`svdvals`),
SPEC §15 (linalg), docs/STABILITY.md.
