---
title: Decimal compatibility and numeric bounds
status: Locked
issue: 1849
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# Decimal compatibility and numeric bounds

[The original Decimal decision](981-decimal-exact-base10.md) establishes exact
base-10 values and explicit rounding. #1865 extends the representation to
special values and signed zero.

## Construction and representation

Use `decimal.Decimal(value=…)` with a string, a signed or unsigned integer of
any width, a `bigint`, or another Decimal. An omitted value means zero.
Whitespace at the original text boundary is stripped and underscores are
ignored. The constructor accepts ASCII digits. Integer input stays exact
through `decimal.from_float(f=…)` and `Decimal.from_float(f=…)`. Binary floats
use their shortest round-trip text with either spelling. A float argument to
`decimal.Decimal()` is a compile error.

The coefficient and exponent are read-only and the field constructor belongs to
the prelude. Equality ignores scale. The hash removes coefficient trailing
zeros, incorporates the resulting exponent, and matches the machine integer
hash for equal values representable as a signed or unsigned machine integer.
A Decimal can be a typed dictionary or set key.

`normalize` removes trailing zeros and canonicalizes zero, and
`to_eng_string` uses powers of three for scientific exponents. `adjusted`
reports the exponent of the leading digit. `as_tuple` returns sign, an immutable
tuple of digits and exponent. `as_integer_ratio` returns a reduced bigint
numerator and positive bigint denominator.

## Arithmetic and limits

Zap retains exact `+ - *` regardless of operand length. Division and other
rounded operations take precision or rounding explicitly at their call sites.
The API has no implicit mutable context, context managers, traps, or status
flags. This resolves #1864 as an intentional divergence from CPython.

Arithmetic and all six comparisons promote signed, unsigned and bigint operands
exactly in either order. Mixed Decimal and binary-float arithmetic and
comparisons, including equality and inequality, are compile errors in either
operand order. `//` truncates toward zero and `%` has the dividend's sign.
`divmod` returns both results. `remainder_near(other)` uses the nearest quotient
with ties to an even integer. Unary plus and `abs` preserve scale.

Text construction accepts stored exponents in `[-1000000000, 1000000000]`.
Rounded operations can return subnormals and signed zeros down to the minimum
adjusted exponent minus `prec - 1`. Exact calculations can reuse these results,
with a representation floor of −1,000,009,999. Alignment can materialize
at most 10,000 decimal places before raising `ValueError`. Comparisons order
adjusted exponents and compare significands without expanding distant scales.
Division precision is 1 through 10,000, with 28 and half-even as the defaults.
A zero dividend yields zero at the difference of the input exponents.

Integral positive powers are exact within the resource bounds. Negative
integral powers use the division defaults for the reciprocal. Fractional powers
use an exact rational comparison for half-even rounding to 28 significant
digits. The absolute exponent numerator is limited to 10,000 and the reduced
denominator to 256. The coefficient and alignment limits bound intermediates.
Zero to the zero power and a negative finite base to a fractional power raise
`ValueError`. Zero to a negative power follows Decimal infinity semantics.

A zero divisor raises `ZeroDivisionError` (#1863). Invalid input and rounding
tags continue to raise `ValueError`. The eight `decimal.ROUND_*` constants are
strings with the same values as the supported rounding tags.

Decimal sums start at a scale-zero decimal zero by default, including on an
empty typed list. `min`, `max`, `sorted`, and `list.sort` compare Decimal values
exactly. Reductions keep the first input on ties, and sorting is stable in both
directions. A Decimal-valued `key=` uses the same comparator.

## Methods and conversions

`sqrt`, `exp`, `ln`, `log10`, `fma`, `logb` and `scaleb` accept named
`prec=` and `rounding=` parameters. Their defaults are 28 significant digits
and half-even. The engine evaluates `fma` with a single rounding. For directed
transcendental rounding, it increases working precision until both bounds round
to the same result. Underflow returns the rounded subnormal or signed zero.
Invalid operations, division by zero, and overflow raise typed errors.

Decimal format specifications support comma grouping. Grouping on integers and
binary floats and the underscore grouping flag raise a format diagnostic.
Decimal format width, precision, and exponent-driven fixed-point padding are
limited to 10,000 places. Explicit fractional precision allows a tiny value to
round before fixed-point rendering. Percent rendering checks the scale after
shifting the decimal point two places.

`quantize(exp, rounding=…)` uses the exemplar's exponent. The parameter is named
`exp` for Python compatibility. The earlier `exemplar=` spelling remains available. `to_integral_value`, `to_integral` and
`to_integral_exact` preserve nonnegative exponents. All three use the same
rounding, with half-even by default. The API has no context flags.
`compare` and `compare_signal` return a Decimal −1, 0 or 1.
`compare_total` and `compare_total_mag` additionally order equal values by
representation. `min`, `max`, `min_mag`, `max_mag` and `same_quantum` use
these numeric or representation rules.

`copy_abs`, `copy_negate` and `copy_sign` preserve the scale. Both signs of zero are false. `canonical` and `conjugate` return the same value.
`radix` returns `Decimal(10)`.

`int(d)` and `d.to_bigint()` truncate exactly into a `bigint`. `d.to_int()`
retains its checked `int64` contract. `float(d)` converts directly from the
decimal digits to binary64. `round(d)` returns a half-even bigint, and
`round(d, ndigits)` returns a Decimal with the requested places.

Decimal constructors and methods keep the supplied parameter names available
as keywords through the module seam and ordinary method binding. Built-in
conversions and operators retain their positional conventions.

## Special values and signed zero

The constructor accepts `NaN`, `sNaN`, `Infinity` (or `inf`), and negative zero.
Special names are case insensitive. A NaN can carry an ASCII-digit payload,
and leading zeros are removed from the payload. The sign of zero is preserved
when parsing and when an operation produces a signed zero.

Quiet NaNs propagate through arithmetic, compare unequal, and are unordered.
Signaling NaNs raise `ValueError` when used in a signaling operation and
`TypeError` when hashed. Decimal's total ordering provides an order for NaNs
and distinguishes the signs of zero. Ordinary equality and hashing consider
the two signs of zero equal. A quiet NaN compares unequal even to itself.
Dictionaries and sets can still recognize the identical object.

Infinities participate in comparisons and arithmetic with the default
General Decimal Arithmetic error rules. Zap reports invalid operations as
`ValueError` and division-by-zero signals as `ZeroDivisionError`. Conversion
of infinity to an integer raises `OverflowError`. The existing `exponent()`
and `as_tuple()` return types require integral exponents and raise `ValueError`
for nonfinite operands. JSON rejects a nonfinite Decimal number.

The portable [libmpdec engine](../../third_party/mpdecimal/README.md) handles
special arithmetic, numeric formatting, and rounded mathematical methods.
