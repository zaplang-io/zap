---
title: C FFI numeric-`array` (ptr, len) marshalling
status: Proposed
issue: 2237
pr:
date: 2026-12-01
domain: runtime
supersedes:
superseded-by:
---

# C FFI numeric-`array` (ptr, len) marshalling

**Status:** Proposed

Part of the C-FFI epic #539 (design `docs/design/c-ffi.md` §4 "Arrays/slices", §5
"Memory ownership & lifetimes"), split off from FFI-4 (#544). FFI-4 shipped the
`(ptr, len)` borrow for contiguous BYTE buffers — `bytes`/`str` and `bytearray`
via `with pin(...)`, and a fresh buffer via `with leaf(n)`. Handing a numeric
`array[T]` to C was deferred because, unlike a byte buffer, it needs a
layout/ABI decision. This ADR records that decision. The same source is correct
under precise-moving Immix and under non-moving Boehm.

## Decision

`with pin(xs) as p:` now accepts a numeric `array[T]`. It **borrows the array's
own contiguous element buffer** as `(p.ptr, p.len)`, pinned in place for the
block, so a C library (BLAS, a codec) can read AND write the elements and the
mutation is visible on the Zap array afterwards.

### A. Contiguity — borrow, and reject strided at runtime

The borrow is the array's own `data` buffer, never a copy. A `ZapArray` is
`{dtype, ndim, dims[], strides[], data, off}`, and `strides == NULL` is exactly
"C-contiguous row-major" — every constructed array, a unit-step 1-D slice window
(`xs[2:5]`, which keeps `strides == NULL` with a non-zero `off`), and a step-1
axis-0 window (`m[0:2]`). A non-NULL `strides` marks a stepped/reversed/transposed
view whose elements are not densely laid out.

A strided array is **rejected with a catchable `ValueError`**, not silently
copied (a copy would break write-back and hide cost) and not handed to C with
strides exposed (deferred). The check is at **runtime** (`zap_ffi_pin_array`),
because contiguity is a runtime property (a view arises dynamically) and a numeric
array is `Ty::Unknown` in sema (#24), so neither contiguity nor the element type
is statically known. The strides read and the pin happen in one call with no
safepoint between; the pin is lowered as a **throwing call** (an `Invoke` under an
enclosing `try`/`with pin`), so the rejection is catchable (nothing is pinned yet
when it raises). A user who wants the copy writes `array(a)` (compacts to
contiguous) and pins that.

### B. `p.ptr` opaque `cptr[cvoid]`; `p.len` = element count; dtype→C mapping

`p.ptr` is `cptr[cvoid]` — the same uniform `Pin` handle as `bytes`/`str`/
`bytearray`/`leaf`. The C **element type is carried by the user's `extern` decl**
(`cblas_dscal(..., cptr[float64] x, ...)`), which is authoritative at the boundary
(#542); the runtime pointer handed over is the correct typed element base
regardless. A **typed** `cptr[T]` for `p.ptr` is NOT done in v1: it would require
promoting numeric `array[T]` from `Ty::Unknown` to a parameterised sema type — the
loose typing is a deliberate array-design choice so array arithmetic is not
wrongly rejected, established by #24 (which BUILT numeric arrays and is CLOSED),
not an open prerequisite — AND parameterising the handle to `Pin[T]`, inconsistent
with the uniform opaque handle and well beyond this ticket. Typed `Pin[T]` is
tracked as #2246, **DEFERRED as a priority call (not blocked)**: the core
array-sema-type change it needs (parameterise `array[T]`'s sema `Ty`, or recover
the dtype at the pin site via a side-channel) carries blast radius — the
array-arithmetic false-rejections the loose typing avoids, or a sema side-channel
that degrades for `auto`/inferred/returned/reassigned arrays — not justified by a
low-value compile-time mismatch check the `extern` decl already provides. Revisit
only if a concrete need arises.

`p.len` is the **element count** (product of all dims, row-major flattened), not a
byte length — matching how numeric C APIs take counts (BLAS `n`); the byte size is
`p.len * sizeof(elem)`, which the caller derives from the dtype.

dtype → C element (reuses the FFI-2 §4 fixed-width table):

| Zap dtype | C element | bytes | `extern` param |
|---|---|---|---|
| `float64` | `double` | 8 | `cptr[float64]` |
| `float32` | `float` | 4 | `cptr[float32]` |
| `int64`/`int32`/`int16`/`int8` | `int64_t`…`int8_t` | 8/4/2/1 | `cptr[intN]` |
| `uint64`/`uint32`/`uint16`/`uint8` | `uint64_t`…`uint8_t` | 8/4/2/1 | `cptr[uintN]` |
| `bool` | `uint8_t` (0/1 byte) | 1 | `cptr[uint8]` |

`complex128` is **deferred** (see §E), not in the v1 mapping.

### C. Multi-dimensional — contiguous, any rank, flattened

v1 supports a C-contiguous array of **any rank**, with `p.len` the total element
count (row-major flattened). Shape/strides are not surfaced (`p` exposes only
`ptr` + `len`); a `(ptr, shape, strides)` surface is a deferred follow-up. A
strided N-D view is rejected by (A).

### D. Write-back — the array's OWN buffer

The pin fixes the array's own `data` buffer (an atomic leaf), so a C write through
`p.ptr` mutates the array in place; the mutation is visible after the region (the
BLAS `scal`/`axpy` contract). This interlocks with (A): borrow-not-copy ⟹ must be
contiguous ⟹ strided rejected. For a contiguous slice *view* (`off != 0`), a write
aliases the parent buffer too — correct view semantics.

### E. complex128 — deferred (ZAP5156), then LIFTED (#2247)

v1 shipped the real fixed-width dtypes (`int8/16/32/64`, `uint8/16/32/64`,
`float32/64`, `bool`) and initially **deferred `complex128`**: Zap's complex128
element is two contiguous `f64` lanes `(re, im)`, 16 bytes, which SHOULD match the
C99 `double _Complex` / `fftw_complex` representation (C99 §6.2.5p13) — but that
in-array ABI match was unverified against a real shim, so rather than hand C a
possibly-mislaid-out buffer, `with pin(array[complex128])` was rejected at the
lowering stage with ZAP5156.

**Lifted by #2247** (`decisions/runtime/2247-complex128-marshalling.md`): a native
`zap_ffitest_complex_checksum` shim reads the borrowed buffer as a real
`double _Complex *` with distinct per-lane weights and the `borrow_complex` golden
confirms the Zap-side value is reproduced byte-for-byte on x86-64 and aarch64. The
ZAP5156 guard is dropped, `complex128 → cptr[cvoid]` (16-byte `(re, im)`) is added
to the §4 mapping, and a complex array now pins through the same dtype-agnostic
runtime path as every real dtype.

## Diagnostics

- **ZAP5156** — originally a lowering-stage rejection of
  `with pin(array[complex128])` (§E); **retired by #2247** once the layout was
  verified (the complex array now pins with no diagnostic). The number is not
  reused. ZAP5153–5155 are the FFI-5 follow-up (#2241 / PR #2245).
- No new **sema** diagnostic: a numeric array is `Ty::Unknown` in sema, so it is
  accepted through the existing ZAP5146 `Unknown` arm (the ZAP5146 message is
  refreshed to name numeric `array[T]` as pinnable); a scalar or a `list` still
  raises ZAP5146.
- The contiguity rejection (§A) is a runtime catchable `ValueError`, not a static
  diagnostic.

## Implementation

- Runtime (`crates/codegen/src/zaprt.c`): `zap_ffi_pin_array` (contiguity check +
  pin `data`, raises on strided), `zap_ffi_array_ptr` (`data + off*elem_size`),
  `zap_ffi_array_count` (total elements); declared in `declare_runtime`.
- Lowering (`crates/ir/src/lower/stmts.rs::lower_pin_with`): a `Ty::Array(dtype,_)`
  arm emitting the array accessors, with the pin as a `throwing_call`.
- Sema (`crates/sema/src/lib.rs`): refreshed ZAP5146 comment/message (acceptance
  via the `Unknown` arm is unchanged).

## Testing

- `tests/golden/ffi_array` (both collectors, deterministic, no heap-byte asserts):
  a borrow per supported dtype, write-back, contiguity rejection (catchable), a
  contiguous slice window, a flattened N-D array, `p.len` = element count, and an
  empty view.
- Host lowering test: `with pin(array[complex])` is rejected with ZAP5156.
- Immix-only runtime self-test `zap_ffi_array_pin_selftest`
  (`runtime._ffi_array_pin_selftest()`, driven from `crates/driver/tests/gc.rs`):
  a pinned array buffer's address is stable and its contents intact (C write-through
  visible) across a forced evacuation.
- Host lowering + sema tests: `crates/ir/tests/ffi_array_2237.rs`,
  `crates/sema/tests/ffi_array_2237.rs`.

## Alternatives considered

- **Silent compacting copy of a strided array** — rejected: breaks write-back and
  hides cost; `array(a)` makes the copy explicit.
- **Exposing `(ptr, shape, strides)` to C** — deferred: too much surface for v1.
- **Typed `cptr[T]` for `p.ptr`** (#2246) — DEFERRED as a priority call, **not
  blocked** (#24 is closed): needs a core array-sema-type change (a parameterised
  `array[T]` sema type, or a pin-site side-channel) plus a `Pin[T]` handle, whose
  blast radius isn't justified by the low-value compile-time mismatch check.
  Revisit only on a concrete need.

## Stability

Experimental, with the rest of the C-FFI surface.
