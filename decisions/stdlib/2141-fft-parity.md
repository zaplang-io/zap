---
title: FFT argument contract and NumPy parity
status: Locked
issue: 2141
date: 2026-12-09
domain: stdlib
---

# FFT argument contract

Amends D-0187.

The FFT seam uses the shared argument binder and NumPy's parameter names.
Normalization accepts `None` and the strings `"backward"`, `"ortho"`, and
`"forward"`. The checker diagnoses invalid literals. An invalid computed string
raises `ValueError`.

Transform inputs are explicit Zap numeric arrays, including boolean and complex
arrays. Use `array[dtype](values)` to convert a list. This keeps rank and dtype
selection at the conversion site. Lengths take integers whose type fits
`int64`. Frequency spacing takes a real numeric scalar.

One-axis calls take `(a, n=None, axis=-1, norm=None)`. Multi-axis calls take
`(a, s=None, axes=…, norm=None)`; `s` and `axes` are integer tuples or lists.
Explicit `axes=None` with a shape selects the trailing `len(s)` axes. The
two-axis entry points default an omitted `axes` to the last two axes. Repeated
axes apply successive transforms in NumPy's order. An entry of `-1` in `s`
uses the input length of that axis. Complex transforms preserve their declared
complex result dtype even when the axis list is empty.

`rfft2`/`rfftn` and `irfft2`/`irfftn` put the half spectrum on the last
listed transform axis. The inverse infers an even length there. The existing
PocketFFT real kernels can also run with the opposite sign for `hfft` and
`ihfft`, using the scale of the public transform direction. Frequency shifts
roll array elements by half the axis length and copy the dtype bytes exactly.

Zap uses catchable `ValueError` for invalid runtime shapes, axes, lengths,
computed normalization strings, and zero frequency spacing. Shape lengths
are checked before allocating the corresponding buffers. Type and binding
errors are reported at compile time.
