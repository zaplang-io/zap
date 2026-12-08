---
title: Reading complex real/imag parts, conjugate, magnitude and angle
status: Accepted
issue: 2153
pr:
date: 2026-12-08
domain: lang
supersedes:
superseded-by:
---

# Reading complex real/imag parts (scalar `complex` and `array[complex]`)

**Status:** Accepted. Complex values could be constructed and computed on but
offered no accessor to read their components back as `float64`, blocking every
API that returns complex results (`fft.ifft(x).real`, `linalg.eig` /
`eigvals`). This adds the read accessors on both the scalar `complex` and the
`array[complex]` dtype. Builds on complex scalars (D-0019) and the complex128
array dtype (#938, SPEC §15).

## Context

Before this change:

- scalar `complex`: `c.real` / `c.imag` raised `ZAP4065`
  (`ty_has_no_attributes` lists `Ty::Complex`); `c.conjugate()` fell through to
  the loose method path and detonated IR lowering with the spanless
  `ZAP6001: method call on a non-struct value`; `abs(c)` raised `ZAP4024`
  (`abs()` explicitly rejected `complex`).
- `array[complex]`: `a.real` / `a.imag` raised the `lower_array_attr`
  "array attribute '…' is unsupported" error; only `.conj()` and `.abs()`
  existed.

Complex is stored as two contiguous `float64` lanes — scalar as a heap
`ZapComplex { re, im }`, array as a dense 16-byte `(re, im)` pair per element —
so the parts are already present; only an accessor surface was missing.

## Decision

### 1. Scalar `complex` accessors

| surface | result | lowering |
|---|---|---|
| `c.real` | `float64` | `zap_complex_real` (read the `re` lane) |
| `c.imag` | `float64` | `zap_complex_imag` (read the `im` lane) |
| `c.conjugate()` / `c.conj()` | `complex` | `zap_complex_conjugate` (negate `im`) |
| `abs(c)` | `float64` | `zap_complex_abs` (`hypot(re, im)`) |
| `c.angle()` / `c.angle(deg=False)` | `float64` | `zap_complex_angle` (`atan2(im, re)`) |

`.real` / `.imag` are **attributes** (no parens), matching Python/NumPy
(`z.real`). `.conjugate()` is Python's spelling for scalars; `.conj()` is
accepted as an alias (symmetry with the array method and NumPy scalars).
`abs(z)` returns the `float64` magnitude where Python returns `float`.

### 2. `array[complex]` accessors

| surface | result | lowering |
|---|---|---|
| `a.real` | `array[f64]` (copy) | `zap_array_real` |
| `a.imag` | `array[f64]` (copy) | `zap_array_imag` |
| `a.conj()` / `a.conjugate()` | `array[complex]` | `zap_array_conj` (existing; `conjugate` alias added) |
| `a.abs()` | `array[f64]` | `zap_array_cabs` (existing) |
| `a.angle()` / `a.angle(deg=False)` | `array[f64]` | `zap_array_angle` |

Shape (including N-D) is preserved; strided inputs are contiguated first (the
existing `zap_array_contig` entry every complex-array op already uses).

### 3. `.real` / `.imag` are COPIES, not writable views (divergence from NumPy)

NumPy returns writable views that alias into the interleaved complex buffer.
Zap returns **fresh `array[f64]` copies**; writing into the result does **not**
affect the source array.

**Justification.** A writable view would be an `f64`-dtype array header aliasing
alternate 8-byte lanes of a 16-byte interleaved complex buffer — element stride
2 `double`s and a lane byte-offset (0 for `.real`, 8 for `.imag`). The `ZapArray`
stride model is expressed in whole-dtype-element units and has no sub-element
byte offset, so a view would require a new stride/offset concept plus alias
tracking across a GC move. Every existing complex-array op already copies on
output (`zap_array_contig` + a fresh contiguous result: `conj`, `abs`, `cneg`,
`cbinop`), so copies are consistent with the dtype's machinery, simple, safe,
and fully satisfy the consumer need (`ifft(x).real` reads values). A writable
view surface is a follow-up if demand appears. The SPEC and goldens state the
copy semantics.

### 4. `.real` / `.imag` on a REAL-dtype array (NumPy behaviour)

- `a.real` returns the **array itself** (NumPy returns the array / a view; the
  dtype is preserved and it is zero-cost). No copy.
- `a.imag` returns a **zeros array of the same dtype and shape**
  (`zap_array_zeros_like`), matching `np.array([1,2,3]).imag` → int zeros,
  `np.array([1.0]).imag` → f64 zeros.
- `a.angle()` on a real array yields `atan2(0, x)` per element (`0` for `x ≥ 0`,
  `π` for `x < 0`), as `np.angle` does on a real array.

### 5. Angle / phase spelling — a built-in method, not a seam function

The angle op is spelled as the method **`.angle(deg=False)`** on both the scalar
`complex` and `array[complex]`, returning radians by default and degrees
(`× 180/π`) when `deg=True`.

- `.angle` (over `cmath.phase` / a free `np.angle`) is chosen for a single,
  uniform surface across scalar and array that matches the existing complex
  method style (`.conj()`, `.abs()`). NumPy's `np.angle` free function is
  exposed here as a method on both operands; `cmath.phase(z)` is subsumed (no
  `cmath` module is added).
- `deg=` gives NumPy `np.angle(a, deg=…)` parity. It is a boolean flag, so it is
  a **keyword**, not positional.
- It is a **built-in intrinsic method**, handled by the sema/lowering
  check+lower pair with the `deg=` keyword parsed **inline** — exactly as the
  array reduction methods parse `axis=` and `bytes.translate` parses its
  positional args. It is therefore **not** a `seam_sigs.rs` row:
  `seam_sigs.rs` / `bind_seam_args` is the registry for module-qualified seam
  free functions (`zlib.compress`, `fs.read_file`), which these value methods
  are not. (Recorded explicitly to answer the `seam_sigs` house rule: it does
  not apply to intrinsic value methods — none of `array.sum(axis=)`,
  `bytes.translate`, etc. carry a row either.)

### 6. Complex → real conversion is OUT OF SCOPE (follow-up)

`array[f64](z)` / `z.astype(f64)` (the issue's `ZAP4028` / `ZAP4024` note) — a
real-from-complex *conversion* — is **not** implemented here. `.real` meets the
stated consumer need (reading the real part back as `array[f64]`), and a lossy
complex→real cast raises its own design questions (Python raises `TypeError` for
`float(z)`; NumPy's `astype(float)` drops the imaginary part with a warning).
Filed as a follow-up; this PR keeps scope to the read accessors.

### 7. Unsupported-type use is a check-time error with a span

- `.real` / `.imag` / `.angle()` / `.conjugate()` on a scalar that is **not**
  `complex`: `.real`/`.imag` on a plain scalar already raise `ZAP4065`
  (`ty_has_no_attributes`), and `.angle()`/`.conjugate()` on an intrinsic scalar
  raise the located `ZAP4080` "value of type '…' has no method '…'" (the
  `#2331` walled-garden path) — both check-time, both with a span.
- An unsupported **attribute/method name on a `complex`** scalar raises a
  located `ZAP4065` / `ZAP4080` naming the supported surface.
- `array` dtype stays loose (#24), so an unsupported array attribute/method
  keeps its existing located `lower_array_attr` / `lower_array_method`
  diagnostic; the two new array accessors are now accepted.

## Consequences

New runtime symbols (all declared in codegen `declare_rt`): scalar
`zap_complex_real`, `zap_complex_imag`, `zap_complex_abs`, `zap_complex_angle`,
`zap_complex_conjugate`; array `zap_array_real`, `zap_array_imag`,
`zap_array_zeros_like`, `zap_array_angle`. None can raise (no `throwing_call`);
all are defined in `zaprt.c` alongside the existing complex helpers and are not
called from any `.inc.c` fragment (no isolation-harness stub needed). SPEC §4.1
(scalar `complex`) and §15 (complex arrays) document the new accessors and the
copy semantics. Goldens cover scalar and array `.real`/`.imag`/`.conjugate()`/
`abs()`/`.angle()` over 1-D, N-D, strided and real-dtype inputs, with
signed-zero, `inf` and `nan` components.
