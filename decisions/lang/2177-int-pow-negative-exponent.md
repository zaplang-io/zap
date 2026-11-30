---
title: int ** negative-constant exponent promotes to f64 (CPython parity)
status: Accepted
issue: 2177
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# `int ** <negative constant>` promotes to `f64` (CPython parity)

**Status:** Accepted

Governing issue I#2177 (numeric-parity probe B2 of epic I#374 / NUM-5, surfaced
again by the Python-compatibility sweep epic I#2171). Settles the question the
issue's `design-decision` label held open: does `int ** <negative>` match
CPython (promote to a float) or keep the deliberate `ValueError`? The decision is
to match CPython for every case a static type system can decide, and to document
the one residual case it cannot.

## Decision

For an all-integer `base ** exp` where both operands are **fixed-width**
integers (`int8`…`int64`, `uint8`…`uint64`; not `bigint`):

1. **Negative constant exponent → `f64`.** When `exp` is a compile-time-constant
   negative integer, the expression is typed `f64` and evaluates to the true
   floating-point power, exactly as CPython: `2 ** -1 == 0.5`, `2 ** -2 == 0.25`,
   `(-2) ** -1 == -0.5`, `10 ** -2 == 0.01`. A constant is an integer literal
   with an optional leading unary `-`/`+` (so `2 ** -1` and `2 ** (-1)` both
   qualify); anything the front end cannot fold is not a constant.
2. **`0 ** <negative constant>` → `ZeroDivisionError`.** The true value is `1/0`,
   so — like CPython — it raises a catchable `ZeroDivisionError` ("0.0 cannot be
   raised to a negative power"), not an infinity. The promoted `**` lowers as an
   `invoke`, so `try`/`except` catches it.
3. **Non-negative constant exponent → `int`.** `2 ** 0`, `2 ** 3` keep the
   wrapping-int64 result (D-0019); unchanged.
4. **Runtime (non-constant) exponent → `int`, raises on a negative value.** The
   static result type cannot depend on a runtime value, so a non-constant
   exponent keeps the integer type and the integer helper (`zap_ipow` /
   `zap_upow`). A negative value at runtime raises the catchable `ValueError`
   ("negative exponent not supported for integer \*\*; use a float base"), as
   before. This is the **one residual divergence** from CPython (which would
   return a float at runtime); promote the base (`2.0 ** e`) for a real power.

Augmented assignment cannot change the target's declared type: `x **= -1` on an
integer `x` would need `x` to become a float, so it is a compile error (`ZAP4002`)
rather than a runtime raise. On a float `x` it is unchanged.

Sema (`int_pow_promotes_to_float`) and IR lowering (`is_int_pow_neg_const`) apply
the **same** predicate, so the inferred type and the emitted code never disagree.

## Rationale

- **CPython is the oracle for the shared subset.** `2 ** -1` returning `0.5` is
  one of the most basic Python numeric facts; a bare `ValueError` was a surprising
  divergence with no upside for the common (literal-exponent) case, which covers
  the reciprocal idiom `x ** -1` and all constant powers.
- **A static result type forces the constant/runtime split.** CPython's rule is
  runtime-value-dependent (`int` for `exp >= 0`, `float` for `exp < 0`). A
  statically-typed `**` must fix one result type at compile time. Promoting the
  *constant* case is decidable and loses nothing; the *runtime* case is the only
  one a static language genuinely cannot match without abandoning the
  integer-typed result, so it is kept integer and documented.
- **Consistent with Zap's existing operator fast paths.** `/` already inlines a
  known-nonzero literal divisor and `<<`/`>>` a literal shift count in range; a
  constant-exponent `**` is the same compile-time-constant specialization, keyed
  on the exponent's sign.
- **`int` stays `int` where it matters.** Typing *all* `int ** int` as `f64`
  (the "always promote" option) would silently turn `2 ** 10` into a float and
  break every integer power in existing code; rejected.

### Alternatives rejected

- **Keep the `ValueError` divergence** (pin as `# diff: diverge`). Rejected by
  the issue's resolution: Zap aims for CPython's runtime semantics over the
  shared subset, and this case has a clean, decidable answer.
- **Type all `int ** int` as `f64`.** Breaks `int ** int -> int` for every
  non-negative power; a large, silent regression.
- **Require the exponent's sign to be compile-time-known (error otherwise).**
  Would make the currently-valid `base ** runtime_exp` a compile error — a
  regression for legitimate non-negative runtime exponents. Keeping the integer
  path for runtime exponents preserves those programs.
- **Route `0 ** -n` through libm `pow` (returns `+inf`).** Diverges from
  CPython, which raises; the dedicated `zap_ipow_neg` guard preserves the raise.

## Consequences

- `int ** <negative constant>` is now an `f64` expression; code that relied on
  it raising (there was no useful value to rely on) changes behavior. The golden
  `tests/golden/int_pow_negative_raises.zap` is retargeted to pin the residual
  *runtime*-exponent raise.
- New runtime helper `zap_ipow_neg(double base, int64 exp) -> double`
  (`crates/codegen/src/zaprt.c`), declared in codegen; it raises
  `ZeroDivisionError` on a zero base. Lowering adds a `Pow` arm to the
  `Expr::Binary` scalar fast path; sema promotes the result type in the binary
  and augmented-assignment arms.
- CPython-diff fixtures `tests/diff/int_pow_neg_exponent.zap` (finite cases) and
  `tests/diff/int_pow_zero_neg_raises.zap` (the zero-base raise) assert
  `# diff: match`; the former replaces the old `probe_b2_int_pow_negative`
  divergence probe.
- Residual, documented divergence: a **runtime**-valued negative exponent over
  integers still raises `ValueError` instead of returning a float. `bigint ** n`
  is out of scope and unchanged.
- `DECISIONS.md` and `CHANGELOG.md` are frozen; this ADR plus
  `changelog.d/2177.changed.md` are the going-forward record. Runtime values are
  pinned by CI (the maintainer's local LLVM is unavailable); host tests cover the
  sema typing (`crates/sema/tests/int_pow_negative_2177.rs`) and the lowering
  dispatch (`crates/ir/src/lib.rs`).
