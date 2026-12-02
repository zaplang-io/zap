---
title: math scalar functions raise on domain / range errors (amends D-0234)
status: Locked
issue: 1773
pr:
date: 2026-12-02
domain: stdlib
supersedes: D-0234 (domain / range policy only)
superseded-by:
---

# `math` scalar functions raise on domain / range errors

**Status:** Locked

## Decision

The real-valued scalar `math.*` functions now **raise** a catchable error on a
domain or range violation, matching CPython, instead of returning the libm
`NaN`/`inf`. This revisits — and supersedes — the "a domain error yields
`NaN`/`inf` (libm) rather than raising" rule of [[D-0234]] (its "Overflow /
domain policy" paragraph and the matching clause in the hyperbolics / special
functions paragraph). The rest of D-0234 stands.

- A **domain** violation raises a catchable `ValueError` with the message
  `"math domain error"` (CPython's message). Covers: `sqrt(x<0)`;
  `log`/`log2`/`log10(x<=0)`; `log1p(x<=-1)`; `asin`/`acos(|x|>1)`;
  `acosh(x<1)`; `atanh(|x|>=1)`; `sin`/`cos`/`tan(±inf)`; `fmod(inf, ·)` and
  `fmod(·, 0)`; `remainder(inf, ·)` and `remainder(·, 0)`; `pow(0, negative)`
  and `pow(negative, non-integer)`; `gamma`/`lgamma` at a pole (0 and the
  negative integers) and `gamma(-inf)`; and `fma` invalid operations
  (`fma(inf, 0, z)`).
- A **range** overflow — a finite argument producing a non-finite result —
  raises a catchable `ArithmeticError` with the message `"math range error"`.
  Covers: `exp`/`exp2`/`expm1`, `sinh`/`cosh`, `pow`, `ldexp`, `gamma`/`lgamma`,
  and `fma`, when the result overflows the IEEE double range.
- A **quiet `NaN` argument propagates** (never raises): `sqrt(nan)` is `nan`,
  `sin(nan)` is `nan`, as in CPython.
- `fsum`'s own special handling (`-inf + inf` → `ValueError`, intermediate
  overflow → `ArithmeticError`) is part of #1772 and is consistent with this.

`math.pow` gets its **own** raising wrapper (`zap_math_pow`); the `**` operator
(`zap_powf`) stays IEEE, so only `math.pow` raises.

The **element-wise array forms** (#505, `math.sqrt(arr)` etc.) keep **IEEE**
results (no raising). They lower through `ArrayUnaryOp`, a separate numeric-kernel
path where per-element raising is neither practical nor consistent with array
math; only the scalar path raises.

## Rationale

CPython raises `ValueError` on a domain error and `OverflowError` on a range
error; the silent `NaN`/`inf` of D-0234 was a readability/debuggability gap
(`math.sqrt(-1.0)` quietly producing `nan` is a classic footgun) and diverged
from the rest of Zap's own `math` module — the integer-math group, `isclose`,
`dist` and `sumprod` already raise catchable errors. Catchable errors shipped
after D-0234 ([[zap#1566]]), so the raising path is now available and uniform
with the rest of the stdlib.

**Why `ArithmeticError` for range errors, not a new `OverflowError`.** CPython's
`OverflowError` is a subclass of `ArithmeticError`. Zap has no distinct
`OverflowError`, and the integer-math group of D-0234 already raises
`ArithmeticError` for a result that overflows the 64-bit range. Reusing
`ArithmeticError` keeps the module internally consistent and avoids minting a new
exception type for this change. A future `OverflowError` (a subclass of
`ArithmeticError`) could narrow these raises without breaking an
`except ArithmeticError` handler.

**Why explicit, errno-free guards.** libm's `errno` convention for distinguishing
a pole (`log(0)` → `ERANGE` in C, but a `ValueError` in Python) from a true
overflow is not portable, and the standalone ASan/UBSan C harness
(`crates/codegen/tests/zapmath_test.c`) must be deterministic. Each wrapper
therefore inspects its argument and result explicitly rather than reading
`errno`.

**Why arrays stay IEEE.** The array forms are a vectorised kernel; raising on the
first bad element would make the result depend on element order and defeat the
point of the mapped form. Keeping them IEEE is the conservative, documented
choice.

## Consequences

- Code that relied on `math.sqrt(-1.0)` etc. returning `nan` must now catch
  `ValueError` (or guard the argument). This is a deliberate parity change to an
  experimental-tier module.
- `docs/PYTHON_DIFFERENCES.md` no longer needs a "math returns NaN/inf instead of
  raising" entry; the remaining deliberate departures it records are
  `floor`/`ceil`/`trunc` → `float64` (D-0234) and range overflow → `ArithmeticError`
  rather than a dedicated `OverflowError`.
- Numeric behaviour is host-verified by `zapmath_test.c` (ASan+UBSan) and the
  `math_domain_range` golden; the lowering wiring (every raising wrapper via
  `throwing_call`) is covered host-side by `math_lower`.

Relates to [[D-0234]] (the `math` scalar surface this amends), [[D-0007]]
(catchable runtime faults), [[D-0168]] (the #505 array-mapped forms kept IEEE),
and [[D-0196]] (`math.fma`).
