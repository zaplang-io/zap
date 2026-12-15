---
title: Descriptive statistics compatibility
status: Proposed
issue: 1824
pr: 2451
date: 2026-12-15
domain: stdlib
supersedes:
superseded-by:
---

# Descriptive statistics compatibility

Epic [#1824](https://github.com/zaplang-io/zap/issues/1824) updates D-0243.
The reference behavior is CPython 3.13.3.

## Signatures and input types

```zap
import statistics


def main():
    print(statistics.mean(data=range(1, 6)))
    print(statistics.variance([1, 2, 3], xbar=None))
    print(statistics.pvariance([1, 2, 3], mu=0))
    print(statistics.multimode(["red", "blue", "red"]))
```

- Arithmetic reductions accept homogeneous iterables of signed machine
  integers, `float64`, or `bool`. Booleans contribute zero or one. Lists,
  homogeneous tuples, sets, ranges, generators, and other typed iterators
  use the same numeric contract. The paired reductions consume each input
  in iteration order and require equal lengths.
- Arithmetic and interpolated quantiles return `float64` values. Regression
  keeps the `(slope, intercept)` tuple. `mode`, `median_low`, and
  `median_high` return `T`, and `multimode` returns `list[T]`. These
  selections support signed integers, `float64`, `str`, `bytes`, `bool`,
  and `char`. Iteration over a string yields codepoints as `char`.
- Use `data=` for a one-input operation. Zap also accepts `x=` and `y=`
  for paired operations, whose operands are positional-only in Python.
  Existing `xs=` and `ys=` spellings remain aliases. Optional tuning
  parameters remain keyword-capable, including `xbar`, `mu`, `n`,
  `method`, and `proportional`.
- A centre takes a real machine scalar, `None`, or `Optional[float64]`.
  An omitted or empty centre computes the mean. A supplied centre measures
  deviation about exactly that point. Centres reject `bool`. Quantile
  count takes a machine integer, quantile method takes `str`, and
  regression's `proportional` takes `bool`.

## Errors and edge cases

`statistics.StatisticsError` and `StatisticsError` name the same exception.
It inherits from `ValueError`, preserving existing handlers. Allocation
failures and numeric overflow use their corresponding runtime exceptions.
Empty data raises `StatisticsError` except for `multimode`, which returns
an empty list. Quantiles repeat a single datum at every cut. Zap validates
the method even for one datum.

Geometric and harmonic means accept zero and reject negative data. Zap
continues validating harmonic-mean input after seeing zero, so a subsequent
negative value still raises. Geometric mean returns NaN for a sample
containing both zero and positive infinity. NaN propagates through the means
except when a zero contributes the harmonic-mean result. A harmonic mean
whose reciprocals all vanish — every value infinite — raises
`StatisticsError` rather than matching CPython's result. Mode counting
treats each NaN occurrence as distinct. Signed zeros count together and the
first selected element retains its sign.

## Numeric behavior

Mean and inferred-centre spread accumulate exact binary moments. The final
binary64 conversion rounds ties to even. Standard deviation rounds the square
root of the exact variance, so it can represent a result whose variance
overflows or underflows. Finite variance above the binary64 range raises
`OverflowError`. Non-finite variance follows the sign of its infinite input
when the infinity signs agree, with NaN for NaN input or opposing infinities.
Standard deviation propagates NaN and returns positive infinity for
infinite spread rather than CPython's incidental `AttributeError`.

Harmonic mean sums the binary64 reciprocals exactly and rounds the quotient
once. Ordinary float covariance, Pearson correlation, and regression use
CPython's rounded centres and accurately rounded products. Integer and
extreme-scale paired inputs use exact centred moments, preserving distinct
integer values and representable results. An explicit centre uses its original
integer or binary64 value. The outputs of `fmean` retain the existing
Shewchuk sum followed by division.

Mode counts use a hash table in expected linear time. Ties keep
first-appearance order. Low and high medians use the shared stable sort and
leave the input intact.

## Fraction and Decimal input (#1827)

The arithmetic and selection reductions accept homogeneous `list[Fraction]` and
`list[Decimal]` and return the matching type: `mean`, `median`, `median_low`,
`median_high`, `variance`, `pvariance`, `mode`, `multimode`, and `harmonic_mean`.
`Fraction` results are exact (reduced rationals); `Decimal` results follow the
active decimal context (28-digit `ROUND_HALF_EVEN` default). `stdev`/`pstdev`
over `Fraction` return `float64` (CPython rounds the square root of the exact
variance); over `Decimal` they return a `Decimal` via the context square root.
`fmean` and `geometric_mean` convert either type to `float64`. Mixing `Fraction`
and `Decimal` in one list, or with real numbers, is a type error. The empty,
single-point and zero-variance edge cases raise `StatisticsError` as for real
data. These exact reductions are pure-Zap (`crates/syntax/src/stats_prelude.zap`)
over the `Fraction`/`Decimal` operators, so they inherit their exactness.

## Weighted means, grouped median, ranked correlation, named regression (#1828)

- `median_grouped(data, interval=1.0)` interpolates the median of grouped data.
- `fmean(data, weights=None)` and `harmonic_mean(data, weights=None)` take an
  optional equal-length `weights` list. A length mismatch raises
  `StatisticsError` (catchable as `ValueError`); a non-positive weighted sum, a
  zero weight-sum, or a negative value raises `StatisticsError`.
- `correlation(x, y, *, method='linear')` adds `'ranked'` (Spearman), averaging
  tied ranks; an unknown method raises `ValueError`.
- `linear_regression(...)` returns a `LinearRegression` value with `.slope` and
  `.intercept`, and it still unpacks as `(slope, intercept)` so existing programs
  keep compiling. A named value struct now destructures by its declared field
  order, which is the enabling language mechanism for this result.

## NormalDist (#1829)

`NormalDist(mu=0.0, sigma=1.0)` is a pure-Zap value object bound by the seam.
Members: read-only `mean`/`median`/`mode`/`stdev`/`variance`; the associated
constructor `NormalDist.from_samples(data)`; `pdf`/`cdf`/`inv_cdf`/`zscore`/
`overlap`/`quantiles`/`samples`; scalar `+ - * /`, distribution `+ -`, unary
`+ -`, `==`, hashing and `repr`. `inv_cdf` ports CPython's Wichura AS 241
rational approximation. A negative `sigma`, `from_samples` with fewer than two
values, `pdf`/`cdf`/`zscore` with `sigma == 0`, and `inv_cdf` with `p` outside
`0 < p < 1` raise `StatisticsError`. Dividing a constant by a distribution or
multiplying two distributions is a type error. `samples(seed=...)` is
deterministic within Zap but does not reproduce CPython's stream (D-0056).

Zap spells the class method `NormalDist.from_samples(data)` (a type-associated
constructor) rather than CPython's `statistics.NormalDist.from_samples(data)`.

## Kernel density estimation (#1830)

`kde(data, h, kernel='normal', *, cumulative=False)` returns a density (or
cumulative) estimator `fn(float64) -> float64`; `kde_random(data, h,
kernel='normal', *, seed=None)` returns a zero-argument sampler. Every CPython
3.13 kernel is supported: `normal`/`gauss`, `logistic`, `sigmoid`,
`rectangular`/`uniform`, `triangular`, `parabolic`/`epanechnikov`,
`quartic`/`biweight`, `triweight`, `cosine`. Empty data, `h <= 0` and an unknown
kernel raise `StatisticsError`. The sampler is deterministic within Zap but does
not reproduce CPython's stream (D-0056).

## Transcendental results

`NormalDist`'s `cdf`/`pdf`/`inv_cdf`/`overlap`/`quantiles` and `kde` call the
platform `libm` (`erf`, `exp`, `log`, `sqrt`), so their last-bit results can
differ across platforms. The goldens compare these with `math.isclose`; exact
integer, `Fraction` and `Decimal` results are compared exactly.
