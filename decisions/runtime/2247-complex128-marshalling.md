---
title: C FFI array[complex128] (ptr, len) marshalling — layout verified, ZAP5156 lifted
status: Proposed
issue: 2247
pr:
date: 2026-12-01
domain: runtime
supersedes:
superseded-by:
---

# C FFI `array[complex128]` marshalling — layout verified, ZAP5156 lifted

**Status:** Proposed

Follow-up to #2237 (`decisions/runtime/2237-numeric-array-ptrlen.md`, epic #539,
`docs/design/c-ffi.md` §4/§5). #2237 shipped the `with pin(array[T]) as p:` borrow
for the real fixed-width dtypes and **deferred `complex128`**: `with pin(
array[complex])` was rejected at the lowering stage with **ZAP5156** (§E of the
#2237 ADR), because the in-array `(re, im)` element layout had not been verified
against the C `double _Complex` ABI and handing C a mislaid-out buffer is a
memory-safety hazard. This lifts that guard once the layout is proven.

## The layout question

Zap's `complex128` element is two contiguous `f64` lanes `(re, im)` — 16 bytes
(#938). C99 fixes `double _Complex` as "an array of two `double`s, the first the
real part and the second the imaginary" (C99 §6.2.5p13), so on the supported
little-endian targets (x86-64 SysV, aarch64 AAPCS, both IEEE-754 `binary64`) the
two representations SHOULD be byte-identical — a Zap `array[complex128]` element
buffer is exactly a C `double _Complex[]` / `fftw_complex[]`. #2237 declined to
rely on "SHOULD" without a shim; this ticket supplies the shim.

## Decision

### 1. Verify with a byte-identity shim, then lift

A test-only runtime shim `zap_ffitest_complex_checksum(const void *p, int64_t n)`
reads the borrowed buffer as a real C99 `double _Complex *` and returns
`Σ creal(z[i])·(i+1) + cimag(z[i])·100·(i+1)`. The **distinct per-lane,
per-index weights** make the result a byte-identity probe: it equals the Zap-side
expectation only if each element is laid out as `(re, im)` contiguous exactly like
`double _Complex` (a swapped, padded or mis-strided layout would skew the sum).
The `borrow_complex` case of the merged `ffi_array` golden pins an
`array[complex]([complex(1.0, 2.0), complex(3.0, 4.0)])`, calls the shim, and
asserts `1007.0` (= `1·1 + 2·100 + 3·2 + 4·200`) under **both collectors** on
x86-64 and aarch64 — the byte-identity proof #2237 asked for.

Given that proof, the **ZAP5156 lowering guard is dropped**. No other compiler
change is needed: the runtime `(ptr, len)` path is already dtype-agnostic
(`zap_ffi_array_ptr` advances `data + off` by `zap_array_elem_size(dtype)`, 16 for
complex; `zap_ffi_array_count` is the element count), so a `complex128` array now
pins through the identical path as every real dtype, with `p.ptr` an opaque
`cptr[cvoid]` carrier the `extern` decl types as `double _Complex *` /
`fftw_complex *`. ZAP5156's number is **retired, not reused**.

### 2. §4 mapping

`complex128 → cptr[cvoid]` (a 16-byte contiguous `(re, im)` f64 pair, C99
`double _Complex` / `fftw_complex`) is added to the normative
`docs/design/c-ffi.md` §4 array-marshalling note and the supported-dtype list.
The contiguity rule (a strided view raises a catchable `ValueError`) and the
borrow/write-back semantics are unchanged from #2237 — complex is just another
dtype through the same path.

## Why this was gated rather than shipped in #2237

Handing C a buffer whose element layout differs from what the `extern` signature
promises is undefined behaviour and a heap-corruption vector. "C99 says so" is a
strong argument but not a test; #2237 chose to ship the dtypes whose layout is
trivially a scalar array and gate the one compound element until a native shim
round-tripped it. That shim is this ticket's deliverable. (If a target had ever
disagreed, the `borrow_complex` golden would fail on CI and the guard would stay —
no silent-corruption path was ever opened.)

## Out of scope (unchanged from #2237)

The `(ptr, shape, strides)` surface for non-contiguous / strided arrays stays a
separate follow-up; a strided complex array is rejected exactly as a strided real
array is. A typed per-dtype `p.ptr : cptr[complex128]` (vs the uniform
`cptr[cvoid]` carrier) is the separate #2246 concern, gated on #24.

## Validation

- **Host (no LLVM):** `crates/ir/tests/ffi_array_2237.rs` —
  `pin_complex_array_borrows_like_the_real_dtypes` now asserts a complex-array pin
  lowers through the same `zap_ffi_pin_array` / `zap_ffi_array_ptr` /
  `zap_ffi_array_count` accessors with **no** diagnostic (the former ZAP5156 case
  is gone).
- **zap-ci, BOTH collectors (gc-immix + gc-boehm), x86-64 + aarch64:** the
  `borrow_complex` case in the merged `ffi_array` golden is the runtime
  byte-identity proof via `zap_ffitest_complex_checksum`. Deterministic, no
  heap-byte assertions.

The C-FFI surface remains **Experimental**.
