---
title: str.encode returns bytes; bytes(str, encoding)
status: Accepted
issue: 2519
pr: 2521
date: 2026-12-17
domain: lang
---

# `str.encode` returns `bytes`; `bytes(str, encoding)`

`str.encode()` used to return a `list[int]` of the UTF-8 byte values. It
predated the `bytes` type and took no arguments, so Python code that wrote
encoded text to a binary stream did not type-check, and `bytes(s, "utf-8")`
was rejected. This is the inverse of the
[decode decision](1459-str-bytes-decode.md).

## Decision

- `s.encode(encoding="utf-8", errors="strict") -> bytes`, with CPython's
  parameter names. `bytes(source, encoding, errors="strict")` and
  `bytearray(source, encoding, errors="strict")` encode a `str` the same way.
  An encoding needs a `str` source and `errors` needs an encoding, as in
  CPython; both are compile-time errors here.
- Codecs: `utf-8`, `ascii` and `latin-1`, matched after CPython's name
  normalization against CPython's alias sets. Any other name raises
  `LookupError("unknown encoding: <name>")` at run time. UTF-16, UTF-32 and
  other codecs are not provided.
- Handlers: `strict`, `replace` (`?`), `ignore`, `xmlcharrefreplace` and
  `backslashreplace`. `surrogateescape` and `surrogatepass` act as `strict`,
  because a Zap `str` holds only Unicode scalar values. An unknown handler
  raises `LookupError` when a character needs it; UTF-8 never consults the
  handler.
- A strict failure raises the new built-in `UnicodeEncodeError` (exception
  id 59), a direct subclass of `ValueError`, matching the flattened
  `UnicodeDecodeError`. Its message is CPython's, naming the single
  character or the range of the run of unencodable characters by code point
  position. It carries no `encoding` / `object` / `start` / `end` / `reason`
  attributes.
- One-argument `bytes(s)` stays UTF-8, as before.

## Consequences

This is a behaviour change. `s.encode()` now has type `bytes`, so a binding
annotated `list[int64]` stops compiling. `len`, indexing (an integer per
byte) and `bytes(s.encode())` keep working, and no first-party package used
the list result. The runtime entry `zap_str_encode` (list) is replaced by
`zap_str_encode_to(s, encoding, errors)`, a throwing call.

The decoder (`str(bytes, encoding)`) still raises `ValueError` for an
unknown encoding and accepts a smaller alias set; aligning it with the
encoder is tracked in #2523.
