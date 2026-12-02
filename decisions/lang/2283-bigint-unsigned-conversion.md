---
title: "bigint <-> unsigned-integer conversion preserves values above int64 range"
status: Accepted
issue: 2283
pr:
date: 2026-12-02
domain: lang
supersedes:
superseded-by:
---

# `bigint` ↔ unsigned conversion above `int64` range (#2283)

**Status:** Accepted. Converting between `bigint` and the unsigned integer types
(`uint8`/`uint16`/`uint32`/`uint64`, and `usize` which lowers to `uint64`) was
wrong or impossible for values above `int64` range, in both directions. This
fixes both directions and pins the semantics.

## Root cause

Both defects were in `crates/ir/src/lower/coerce.rs`, which had no unsigned
lane for the `bigint` conversions:

1. **`bigint(u)` built the wrong magnitude.** The `coerce(.. -> Ty::Bigint)` arm
   coerced *any* integer source to `Ty::I64` and called the signed
   `zap_bigint_from_i64`. For an unsigned source above `INT64_MAX` the same-width
   `I64` coerce is a bit reinterpret (#552), so `bigint(uint64(18446744073709551615))`
   arrived as a negative `int64` and built `bigint(-1)`.

2. **`uint64(b)` could not represent values above `int64` range.** The
   `convert(Ty::Bigint -> int width)` arm had only `zap_bigint_to_i64` /
   `zap_bigint_to_i32`; an unsigned target reused the signed `to_i64`, which
   raises `bigint does not fit in int64` for any value `> INT64_MAX`, even when a
   `uint64` could hold it.

## Decision

- **`bigint(u)`** (unsigned source → bigint): zero-extend the source to `uint64`
  and build from the unsigned magnitude via a new `zap_bigint_from_u64`. The true
  value is preserved for every unsigned width, up to `uint64` max. Narrower
  unsigned widths (`uint8`/`16`/`32`) and `usize` zero-extend to `uint64`
  cleanly. The signed `bigint(i)` path is unchanged.

- **`uintN(b)`** (bigint → unsigned target): take the exact value for a bigint in
  `[0, 2^64)` via a new `zap_bigint_to_u64`, then modular-truncate down to a
  width narrower than `uint64`. `uint64(bigint)` is now reachable above
  `INT64_MAX`; `uintN(bigint)` matches the fixed-width `uintN(uint64)` reinterpret
  (truncation) the types already use. The signed `int64(bigint)` / `int32(bigint)`
  paths are unchanged.

### Range-checking vs modular wrap (the deliberate asymmetry)

`bigint` → fixed-width conversions are **range-checked in both sign directions**,
not modular-wrapping. This matches the long-standing signed `int64(bigint)`,
which *raises* `bigint does not fit in int64` rather than truncating. Therefore:

- A **negative** bigint converted to any unsigned target raises a catchable
  `OverflowError` (`cannot convert negative bigint to uint64`). It does **not**
  two's-complement-reinterpret to a large positive value.
- A bigint **`>= 2^64`** converted to an unsigned target raises a catchable
  `OverflowError` (`bigint does not fit in uint64`), *before* any narrowing — so
  `uint8(bigint("18446744073709551616"))` raises rather than truncating.
- Narrowing of a bigint already confirmed to be in `[0, 2^64)` **does** modular-
  truncate to the target width (`uint8(bigint("300")) == 44`), exactly as
  `uint8(uint64(300))` does.

`OverflowError` is a subclass of `ArithmeticError` (CPython parity), so either
`except OverflowError` or `except ArithmeticError` catches these faults. This is
distinct from the fixed-width same-width reinterpret `uint64(int64(-1))`, which
is a pure bit-pattern cast (no "true value" to range-check) and stays a wrapping
reinterpret per #552. A `bigint` carries an exact signed value, so a negative one
is genuinely not a `uint64`.

The existing signed `int64(bigint)` overflow still raises its historical bare
`Exception` (`zap_panic`); the new unsigned path raises the more precise,
CPython-aligned `OverflowError`. Upgrading the signed path to `OverflowError` is
left as a separate, behaviour-visible change (out of scope here, per the
one-issue-one-PR rule and the brief's "keep the signed path exactly as is").

## Implementation

- `crates/codegen/src/zaprt.c`: `zap_bigint_from_u64(uint64_t)` (next to
  `zap_bigint_from_i64`) and `zap_bigint_to_u64(void*)` (next to
  `zap_bigint_to_i64`), the latter raising `OverflowError` outside `[0, 2^64)`.
- `crates/codegen/src/lib.rs`: `declare_rt` for both (physically `i64`-word).
- `crates/ir/src/lower/coerce.rs`: route an unsigned source through `from_u64` in
  `coerce(.. -> Bigint)`, and an unsigned target through `to_u64` in
  `convert(Bigint -> int)`.

No `seam_sigs.rs` / `seam_kwargs.rs` change: these are built-in numeric
conversions (`bigint(x)` / `uintN(x)`), not stdlib functions with keyword
arguments.

## Tests

- `tests/golden/bigint_unsigned_conv.zap` (merged fixture, #2206): every unsigned
  width, the `int64` boundary (`max`, `max+1`), `uint64` max, zero, both-direction
  round-trips, negative→unsigned raise, `>= 2^64`→unsigned raise, and
  bigint→narrower-unsigned modular truncation. Expected values cross-checked
  against CPython `int`.
- `crates/codegen/tests/zapbigint_test.c` + `zapbigint_c.rs`: host-side ASan+UBSan
  numeric gate for `zap_bigint_from_u64` / `zap_bigint_to_u64` (limb layout,
  round-trips, and the raise paths), for the laptop CI that cannot build the LLVM
  codegen.

## Impact

Unblocks stdlib(json) #1806 / PR #2284, whose typed `@derive(Json)` *decode* of a
`uint64` field above `int64` range documented this gap and raised catchably rather
than working around it (core-defect golden rule). Likely also underlies parts of
stdlib(math) #1771 and stdlib(fractions) #1846 (unsigned/bigint mishandling);
those are related and handled separately.
