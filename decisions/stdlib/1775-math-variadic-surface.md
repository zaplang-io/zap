---
title: math variadic hypot/gcd/lcm are positional-only; new 3.13/3.15 surface
status: Locked
issue: 1775
pr:
date: 2026-12-02
domain: stdlib
supersedes: D-0234 (gcd/lcm/hypot keyword rows only)
superseded-by:
---

# `math` variadic forms are positional-only; added surface

**Status:** Locked

## Decision

Close the remaining CPython `math` surface gaps, and make `hypot` / `gcd` / `lcm`
**variadic and positional-only**.

- **Variadic, positional-only:** `hypot(*coordinates)`, `gcd(*integers)`,
  `lcm(*integers)` take any number of positional arguments (0 or more) and take
  **no keyword arguments**, matching CPython. Their `seam_sigs` rows (the
  `gcd(a=, b=)` / `hypot(x=, y=)` keyword forms D-0234 gave them) are **removed**;
  the sema facet rejects a keyword argument to them (`ZAP4023`). `gcd()` is `0`,
  `lcm()` is `1`, `hypot()` is `0.0`, `gcd(x)` is `|x|`. They are lowered by
  folding the binary runtime function pairwise from the identity (`hypot` reuses
  the scaled libm `hypot`, so it never spuriously overflows).
- **Optional trailing arguments:** `log(x, base)` (natural log when `base` is
  omitted), `perm(n, k=None)` (`perm(n)` selects all `n`, i.e. `n!`),
  `nextafter(x, y, steps=1)` (`steps` applied iteratively; a negative `steps`
  raises `ValueError`). Each keeps/gains a trailing-optional `seam_sigs` row and
  is filled in lowering via `args.get(i)` (the `isclose` precedent), so the
  keyword forms (`log(x=, base=)`, …) work.
- **New functions:** `ulp(x)` (3.9), `fmax(x, y)` / `fmin(x, y)` /
  `isnormal(x)` / `issubnormal(x)` / `signbit(x)` (3.15). `fmax`/`fmin` ignore a
  single `NaN` operand (C `fmax`/`fmin`); `signbit(-0.0)` is `True`.
- **`prod`** gains a keyword-only `start` (default 1), filled in lowering (a
  float `start` promotes an integer product to `float64`). See the #1774 work for
  `prod`/`fsum`/`dist`/`sumprod` accepting arbitrary iterables.

## Rationale

CPython's `hypot`/`gcd`/`lcm` are variadic and positional-only; `gcd(a=1, b=2)`
is a `TypeError` there. D-0234 gave the then-two-argument forms keyword rows for
convenience, but the variadic form has no fixed parameter names to key on, and
keeping the old rows would misdescribe the signature and admit keyword calls that
CPython rejects. Making them positional-only is the faithful choice and the one
#1773/#1769's "parity, nothing deferred" directive calls for.

The optional-trailing and new-function additions are mechanical libm / small
wrappers wired through the existing seam facets, following the `isclose`
trailing-default pattern rather than inventing a new mechanism.

## Consequences

- **Breaking (experimental tier):** `math.gcd(a=…, b=…)`, `math.lcm(a=…, b=…)`
  and `math.hypot(x=…, y=…)` no longer type-check — use positional arguments.
  The positional forms `gcd(a, b)` / `hypot(x, y)` are unchanged, and the new
  variadic forms are a superset.
- `log2`/`log10` remain single-argument (CPython has no base parameter on them);
  only `log` takes a base.
- `nextafter(x, y, steps)` applies `nextafter` iteratively and stops once the
  value reaches `y` / `±inf`, so a large `steps` terminates.

Relates to [[D-0234]] (the surface this extends; its `gcd`/`lcm`/`hypot` keyword
rows are removed), [[D-0213]] (the one-row-per-arg seam rule), and the #1773
domain/range raising (which `log`/`perm`/`nextafter`/`pow` participate in).
