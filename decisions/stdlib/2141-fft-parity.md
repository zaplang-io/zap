# FFT argument contract (#2141)

Status: Accepted. Amends D-0187.

The FFT seam uses the shared argument binder and NumPy's parameter names.
Normalization accepts `None` and the strings `"backward"`, `"ortho"`, and
`"forward"`. The checker diagnoses invalid literals. An invalid computed string
raises `ValueError`.

Transform inputs are explicit Zap numeric arrays, including boolean and complex
arrays. Use `array[dtype](values)` to convert a list. This keeps rank and dtype
selection at the conversion site. Lengths take integers whose type fits
`int64`. Frequency spacing takes a real numeric scalar.
