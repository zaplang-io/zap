---
title: Python-style random APIs
status: Accepted
issue: 1814
pr: 2356
date: 2026-12-08
domain: stdlib
supersedes: D-0056, D-0133, and D-0189 (random contracts)
superseded-by:
---

# Python-style random APIs (#1814)

This decision updates the scalar `random` contract in D-0056 and the overload
selection in D-0189. Zap's module-level generator and each
`random.Random(seed=None)` instance use xoshiro256**. A seed reproduces a stream
within a Zap version. CPython uses Mersenne Twister. The separate NumPy-style
PCG64 stream uses the existing `default_rng(seed)` API.

The PCG64 surface treats explicit `None` the same as omission for
`default_rng(seed=None)`, scalar draws with `size=None`, and uniform
`choice` probabilities with `p=None` (#2363).

## Seeds and state

`seed(a=None)` accepts booleans, signed and unsigned integers, `bigint`, real
floats, `str`, `bytes`, and `bytearray`. Omission or literal `None` reseeds from
system entropy, with a process-local time fallback for the pseudorandom
generator. Integer seeds use their absolute magnitude, including the minimum
`int64`. Positive machine-sized integer streams retain the existing behavior.
Integral floats use the integer seed path. Text is encoded as UTF-8 and seeded
like the equivalent bytes. Larger integers and byte buffers are folded into
the 64-bit seed, so collisions are possible. The original `n=` is a supported
alias for `a=`. CPython's historical `version=` compatibility argument is
outside the Zap interface.

`getstate()` returns an immutable opaque snapshot. Use `setstate(state)` to
restore it to the module generator or any `Random` instance. Snapshots are
in-process values. `SystemRandom()` draws through the runtime OS CSPRNG and
raises `OSError` on entropy failure. Its `seed` method has no effect and its
state methods raise `RuntimeError`. Values from both constructors support the
module's scalar methods through ordinary method-call syntax and can be bound
with `auto`. Generator access is synchronized, and individual draws can
interleave in concurrent calls.

## Functions and arguments

| Signature | Behavior |
|---|---|
| `random()`, `uniform(a, b)` | A float64 draw in [0, 1), or a uniform float between the given real bounds |
| `randint(a, b)` | A uniform inclusive signed int64 draw, including the entire int64 domain |
| `randrange(start, stop=None, step=1)` | A uniform member of the half-open integer range, with either step direction |
| `getrandbits(k)` | A nonnegative `bigint` with at most `k` bits, positional-only |
| `randbytes(n)` | `bytes` of the requested length |
| `choice(seq)` | One element of an indexed sequence |
| `shuffle(x)` | An in-place list permutation |
| `sample(population, k, *, counts=None)` | A new list drawn without replacement, with optional nonnegative counts |
| `choices(population, weights=None, *, cum_weights=None, k=1)` | A new list drawn with replacement, optionally from relative or cumulative weights |

Integer bounds and counts use signed machine range. `bool` is accepted as
0 or 1. Wider types without an implicit safe int64 representation require an
explicit conversion for these arguments. `randrange` with a zero step or empty
range raises `ValueError`. Empty `choice` sequences raise `IndexError`.
`choice`, `sample`, and `choices` accept lists, deques, homogeneous fixed or
variadic tuples, strings, byte buffers, ranges, statically typed rank-one
arrays, and structs with `__len__` and integer `__getitem__` methods.
String draws return one Unicode code point as `str` and byte draws return
`int64`. `sample` and `choices` require an element type that Zap can store in
a list. The population is read by index. Sparse unweighted samples use space
proportional to the sample size, even for large ranges.
These operations preserve Zap value semantics. Value-struct
elements are copied, including nested value structs. Reference struct
elements share the instance. This value-copy rule also applies to
`crypto.choice`, whose existing empty-list `ValueError` remains part of its API.

`choices` accepts integer or real weights of the same length as the
population. Relative weights must be nonnegative, cumulative weights must be
nondecreasing, and the total must be finite and positive. Zap checks integer
cumulative ordering before rounding to its floating-point sampling precision (#2403). Supplying both
weight forms is a compile-time error. The unweighted form uses exact bounded
integer draws. Negative `k` yields an empty list for `choices` and raises
`ValueError` for `sample`.

## Distributions

For finite endpoints and a valid triangular mode, `uniform` and `triangular`
keep draws within the interval even when subtracting the endpoints would
overflow. This differs from CPython on such wide ranges (#2410).

The module and both instance types provide `triangular(low=0, high=1, mode=None)`,
`gauss(mu=0, sigma=1)`, `normalvariate(mu=0, sigma=1)`,
`lognormvariate(mu, sigma)`, `expovariate(lambd=1)`,
`gammavariate(alpha, beta)`, `betavariate(alpha, beta)`, `paretovariate(alpha)`,
`weibullvariate(alpha, beta)`, `vonmisesvariate(mu, kappa)`, and
`binomialvariate(n=1, p=0.5)`. The exponential parameter is a rate. The gamma
parameters are shape and scale. The Weibull parameters are scale and shape. A finite power that exceeds
float64 range raises `OverflowError` (#2391).
These kernels use the selected generator. The two normal methods share a
Box–Muller implementation without a cached variate. Gamma uses the
Marsaglia–Tsang algorithm, and binomial sampling reduces dense cases using
beta-distributed order statistics.

## NumPy overloads

The object returned by `default_rng` is an opaque nominal Generator handle.
Continue to use it as the first positional argument to the NumPy-style
functions. In those calls, options such as `size`, `endpoint`, `replace`,
`p`, and `shuffle` remain keyword arguments. Ordinary byte buffers are valid
on the Python side where a sequence is expected.

[Python 3.13 random module reference](https://docs.python.org/3.13/library/random.html)
