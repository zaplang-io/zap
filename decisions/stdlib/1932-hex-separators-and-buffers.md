---
title: Hex separators and bytes-like inputs
status: Accepted
issue: 1932
pr:
date: 2026-12-03
domain: stdlib
supersedes:
superseded-by:
---

# Hex separators and bytes-like inputs

`hex.encode(data[, sep[, bytes_per_sep]])` and its `crypto.hex` alias return
lowercase text. A separator is a one-character ASCII string or one byte of
ASCII data, including NUL. Invalid separators raise `ValueError` even for empty
input or when the group size is zero. Separators go between groups. A positive
group size counts from the right and a negative one from the left. The default
size is 1. Omitting the separator, or supplying a size of zero (or one at least
as large as the input), produces unseparated hex.

Both settings accept keywords, but `bytes_per_sep` groups output *with* a
separator and so is meaningful only alongside `sep`: supplying `bytes_per_sep`
without a separator is a compile error (`ZAP4025`), not silently unseparated
output — grouping needs a delimiter, and CPython has no such call form
(`sep`/`bytes_per_sep` are positional-only there). The compiler distinguishes an
omitted `sep` from an explicit `None`, which is an argument type error. The
group size uses the full signed 64-bit range.

The codecs accept `str`, `bytes`, `bytearray`, and `bytesview`. A `str` contributes its
UTF-8 bytes, and a view contributes its byte window. All four share one runtime
codec without an input copy. `hex.decode` and `crypto.unhex` require contiguous
digit pairs, preserving the existing strict transfer decoding contract.
