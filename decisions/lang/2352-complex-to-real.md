---
title: Complex → real conversion (scalar and array) stays rejected; steer to `.real`
status: Accepted
issue: 2352
pr:
date: 2026-12-08
domain: lang
supersedes:
superseded-by:
---

# Complex → real conversion (scalar `complex` and `array[complex]`)

**Status:** Accepted. This is the follow-up split off from #2153
(decisions/lang/2153-complex-parts.md §6), which added the complex *read*
accessors (`.real` / `.imag` / `.conjugate()` / `abs(z)` / `.angle()`) and
deliberately left the lossy complex→real *conversion* out of scope. This decides
the three open questions the issue poses and records them; the outcome is **keep
rejecting on all three**, with the diagnostics steered to the explicit `.real`
path.

## Context

A lossy complex→real conversion has three candidate surfaces:

```zap
float64 f = float64(z)        # scalar numeric conversion of a complex
auto r = array[f64](a)        # a complex→real dtype ARRAY cast
auto r2 = a.astype(f64)       # a general per-array dtype-conversion method
```

Python / NumPy reference:

| Python / NumPy | result |
|---|---|
| `float(z)` | **raises `TypeError`** (Python forbids it) |
| `a.astype(float)` / `np.asarray(a, float)` on a complex array | drops the imaginary part with a `ComplexWarning` |
| `a.real` | the real part, no warning (Zap: already supported, #2153) |

Zap already exposes the explicit real-part path on both operands (#2153):
`z.real` (→ `float64`) and `a.real` (→ a fresh `array[f64]` of the same shape).
`a.real` is **exactly** NumPy's `astype(float)` result — the real lanes as an
`f64` array — but named, non-lossy at the call site, and warning-free because the
drop is explicit.

## Decision

### 1. Scalar `float64(z)` / `int64(z)` / … — KEEP REJECTING (`ZAP4024`)

A numeric conversion of a `complex` scalar stays a check-time type error
(`ZAP4024`, located on the argument), matching Python's `float(z)` / `int(z)`
`TypeError`. This holds for every numeric target (`float32`/`float64`,
`int8`..`int64`, `uint8`..`uint64`, `usize`, and the `f*`/`i*`/`u*` aliases).

The diagnostic now names the explicit path:

> `float64() cannot convert a complex value; read the real part with `z.real`
> (Python forbids `float(z)`)`

**Rationale.** Python parity (silent "take the real part, discard the rest" is a
footgun Python refuses), and `z.real` already gives precisely the intended value
with the intent written at the call site.

### 2. `array[f64](complex_array)` — KEEP REJECTING (`ZAP4028`), steer to `.real`

A complex→real dtype array cast stays rejected (`ZAP4028`, located on the
argument). When the argument is a statically-known complex array and the target
is a real dtype, the message steers to `.real`:

> `cannot cast a complex array to a real dtype; read the real part with `a.real`
> (a fresh `array[f64]` copy that drops the imaginary part)`

Any other non-list-literal argument (a real-array variable, or a complex target
dtype) keeps the pre-existing generic message (`array construction supports only
a (possibly nested) list literal, not a list variable or iterable`).

**Rationale.** There is **no array→array dtype-cast constructor surface in Zap
at all**: `array[dtype]([...])` accepts only a (possibly nested) list *literal*,
never an array variable, for *any* dtype — so `array[f64](a)` is already rejected
for every `a`. Allowing a complex-array argument here would mean inventing a
general array dtype-cast feature (defined for every dtype pair: narrowing,
int↔float, signed↔unsigned, bool, …), which is far out of proportion to this
issue and a design in its own right. `a.real` already yields NumPy's
`astype(float)` result without a silent lossy cast. We therefore match Python's
scalar rejection and steer the array case to the explicit, warning-free `.real`.

**Divergence from NumPy, recorded:** NumPy *performs* the cast and emits a
`ComplexWarning`; Zap *rejects* it and names `.real`. Zap has no runtime warning
channel for a compile-time type decision, and the explicit accessor makes the
drop unambiguous at the source, so a reject-and-steer is strictly clearer than a
warn-and-drop here.

### 3. No `a.astype(dtype)` method — NOT ADDED (own follow-up)

`.astype(dtype)` is a broad general-array dtype-conversion feature spanning every
dtype pair, not a complex-specific one, so it is **out of scope** for this issue
and is filed as its own follow-up. On an array it stays the existing located
loose-array lowering rejection (`'astype' is not an array method; …`, arrays are
typed loosely per #24). No `astype` surface is introduced on any type.

## Consequences

- **No new runtime symbols**, no lowering changes, no golden, no conformance
  claim: every path is a *rejection*, so nothing new is executed. The two
  user-facing diagnostics (`ZAP4024` scalar, `ZAP4028` array) gain a `.real`
  steer; the array steer is gated on a statically-known `array[complex]`
  argument against a real target dtype, so the generic message is unchanged for
  every other rejected form.
- SPEC §4.1 (scalar `complex`) and §15 (complex arrays) state the conversion
  rule (reject; use `.real`) and the NumPy divergence.
- Tests pin the *located* rejections with spans (`crates/sema/tests/
  complex_to_real_2352.rs`) and the `.astype`/no-cast-symbol lowering guards
  (`crates/ir/tests/complex_to_real_2352.rs`); `z.real` / `a.real` acceptance is
  re-asserted so the recommended replacement stays green.
