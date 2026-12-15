---
title: Exact Fraction compatibility and numeric bounds
status: Locked
issue: 1838
date: 2026-12-15
domain: stdlib
supersedes: 982
superseded-by:
---

# Exact Fraction compatibility and numeric bounds

The [original Fraction decision](982-fractions-exact-rational.md) established
canonical arbitrary-precision rational values. A Fraction remains a reduced
`bigint` numerator and positive `bigint` denominator. The unique zero is
`0/1`. Its fields are read-only and its field constructor is internal.

## Construction and errors

`fractions.Fraction(numerator=0, denominator=None)` takes a signed or unsigned
integer of any width, `bigint`, `bool`, a Fraction, a finite Decimal, or text.
The two-argument form divides integer or Fraction inputs exactly. Text accepts
ASCII decimal digits, single underscores between digits, and Unicode
whitespace at the outer boundaries or around the ratio slash. The sign on a
text ratio belongs to the numerator. Text exponents and effective decimal
scales outside `[-10000, 10000]` raise `ValueError`.

Use `fractions.from_float(f=…)` or `Fraction.from_float(f=…)` to take the
exact binary value of a float. NaN raises `ValueError` and infinity raises
`OverflowError`. `fractions.from_decimal(dec=…)` and
`Fraction.from_decimal(dec=…)` use Decimal's exact ratio. Both conversions
also accept exact integer input. Passing a float to the ordinary Fraction
constructor is a compile error.

A zero denominator or divisor raises `ZeroDivisionError`, a subtype of
`ArithmeticError`. Invalid text raises `ValueError`. Callers relying on
`except ValueError` for a zero denominator or divisor need to change the
handler to `except ZeroDivisionError` or `except ArithmeticError`.

## Operators and protocols

Arithmetic and all six comparisons between Fraction values are exact. Convert
other operands explicitly with `fractions.Fraction(…)`. Comparing with bare
`None` follows Zap's reference nullability rules. Exponentiation takes an
integral exponent compatible with `bigint`. Negative powers invert the
ratio. Fractional powers require an explicit conversion to float.

Floor division returns a `bigint`. Remainders follow the divisor's sign and
`divmod` returns `(bigint, Fraction)`. Unary plus, negation and `abs` preserve
the exact type. Zero is false and the normalized ratio is hashable. Typed
`sum` uses the Fraction additive identity unless a Fraction start is supplied.
Sorting, extrema, heaps, and bisect use the exact comparator.

`numerator()`, `denominator()` and `as_integer_ratio()` return the canonical
components. `real()`, `imag()` and `conjugate()` expose the real and imaginary
parts of a rational. `int()` and `math.trunc()` truncate to `bigint`.
`math.floor()` and `math.ceil()` also return `bigint`. `round(f)` returns a
half-even `bigint`, while `round(f, ndigits)` returns a Fraction with exact
half-even rounding for places in `[-10000, 10000]`.

`limit_denominator(max_denominator=1000000)` uses signed continued fractions.
Ties select the smaller denominator, then the smaller value. `float(f)` and
`f.to_float()` round the exact ratio to binary64, including subnormal values
and signed underflow. Overflow raises `OverflowError`.

The empty format spec gives the canonical rational text. Fixed-point `f` and
`F` and percent `%` format the exact ratio with half-even rounding. The
decimal formatting engine applies the common sign, grouping, and padding
options after rounding. Fraction numeric formatting supports up to 10,000
fractional places. Other Fraction presentation types are listed in the
[Python differences](../../docs/PYTHON_DIFFERENCES.md#fractionsfraction-982).

The module constructors bind Python parameter names through the seam registry.
Instance methods bind their declared parameters through ordinary method calls.
