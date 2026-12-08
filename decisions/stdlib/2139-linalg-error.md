---
title: LinAlgError (⊂ ValueError) for linalg numerical failures; reject non-finite eigen input
status: Locked
issue: 2139
pr:
date: 2026-12-08
domain: stdlib
supersedes:
superseded-by:
---

# `LinAlgError` for `linalg` numerical failures

**Status:** Locked

## Decision

Introduce a dedicated built-in exception type **`linalg.LinAlgError`**
(`ZAP_EXC_LINALG_ERROR = 32`, parent `ValueError`) and raise it from every
`linalg` numerical failure, replacing the provisional bare `ValueError` that
#926 (D-0183) raised. It mirrors `numpy.linalg.LinAlgError`, which is itself a
subclass of `ValueError`.

`linalg.LinAlgError` is raised for:

- a **singular** matrix (`inv`, `solve`, `det` returns `0.0` and does not raise);
- a **non-positive-definite** `cholesky`;
- a **non-square / wrong-rank** operand (`linalg: expected a square 2-D matrix`,
  `linalg: expected a 2-D matrix`);
- a **non-convergent** eigenvalue or SVD iteration;
- **non-finite** (inf / NaN) input to an eigensolver (`eig` / `eigvals` /
  `eigh` / `eigvalsh`) — see below.

Because `LinAlgError ⊂ ValueError ⊂ Exception`, every `except ValueError` (and
`except Exception`) handler written against #926's behaviour keeps working with
no migration; `except linalg.LinAlgError` opts into the finer distinction:

```zap
import linalg

def main():
    try:
        auto x = linalg.inv(array[f64]([[1.0, 2.0], [2.0, 4.0]]))
    except linalg.LinAlgError:
        print("singular")            # dedicated type
```

**Operand *alignment* mismatches stay a plain `ValueError`.** `solve` / `lstsq`
with incompatible `a` / `b` shapes (`a and b shapes are not aligned`, `b must be
1-D or 2-D`) raise `ValueError`, not `LinAlgError` — matching NumPy, which raises
`ValueError` for a dimension mismatch and reserves `LinAlgError` for the
numerical/structural failures above.

## Non-finite eigen input

`numpy.linalg.eig` / `eigvals` raise `LinAlgError: Array must not contain infs
or NaNs`. Zap previously ran `dgeev`, which on some providers (Apple Accelerate)
returns `info == 0` with a NaN eigenvalue, so the call succeeded silently with
garbage. The eigensolvers now scan the operand and raise `LinAlgError` on any
inf/NaN before calling LAPACK. (`eigh` / `eigvalsh` are included — they had the
same silent-NaN behaviour.) The other `linalg` functions are unchanged on
non-finite input in this slice; widening the finiteness check to the full
surface is a follow-up if a provider is found to return garbage there.

## Rationale

- **Spelling: `linalg.LinAlgError`.** NumPy's own name is
  `numpy.linalg.LinAlgError`; a Zap program writes `import linalg` and so
  `linalg.LinAlgError`. A module-qualified built-in exception follows the
  `zlib.error` precedent (#2102) exactly — recognized by sema's
  `is_exception_type`, mapped to its id in lowering's `exception_type_id_name`,
  nameable in an `except` clause with no new parser work.

- **Parent `ValueError`, not `Exception`.** #926 (D-0183) deliberately chose
  `ValueError` as the provisional type for a bad shape / singular matrix. Keeping
  that parent makes the dedicated type a purely additive refinement — the same
  trade the `RegexError ⊂ ValueError` decision made (#1582,
  decisions/lang/1582-regex-error.md). This matches NumPy's own tree
  (`LinAlgError` subclasses `ValueError`), so it is parity, not a divergence.

- **Revisiting D-0183.** D-0183 chose *not* to add a dedicated type. Zap has
  since added `ValueError` subclasses (`RegexError`), establishing the pattern,
  so the earlier decision is revisited here and reversed: the dedicated type is
  added, non-breakingly.

## Consequences

- A `linalg` numerical/structural failure now raises `LinAlgError` instead of
  the base `ValueError`. Non-breaking for `except ValueError` / `except
  Exception`; `except linalg.LinAlgError` is newly available.
- The new id `32` is the next free `ZAP_EXC_*` id (after `ZAP_EXC_ZLIB_ERROR =
  31`). A concurrent PR that also extends the enum must renumber on rebase so the
  id stays unique and contiguous.
- `eig` / `eigvals` / `eigh` / `eigvalsh` reject inf/NaN input up front; a
  program that previously received a silent NaN result now gets a catchable
  `LinAlgError`.

See also decisions/lang/1582-regex-error.md (`RegexError ⊂ ValueError`),
decisions/stdlib/2100-zlib-parity.md (`zlib.error`, the module-qualified
precedent), and SPEC §9 (the built-in exception hierarchy) / §15 (linalg).
