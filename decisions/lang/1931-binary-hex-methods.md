---
title: Hex methods on binary values
status: Accepted
issue: 1931
pr:
date: 2026-12-03
domain: lang
supersedes:
superseded-by:
---

# Hex methods on binary values

`bytes`, `bytearray`, and `bytesview` expose `.hex([sep[, bytes_per_sep]])` and
return lowercase `str`. The method and the module function share the
[grouping rules](../stdlib/1932-hex-separators-and-buffers.md). A borrowed view
encodes its own byte window.

`bytes.fromhex(s)` and `bytearray.fromhex(s)` accept one positional `str`, as
in Python 3.13, and return a fresh value of the indicated type. They ignore
ASCII whitespace at byte boundaries. A hex digit must be followed by the
second digit of its pair. Incomplete pairs and invalid characters raise
`ValueError` with the offending position. The module decoder keeps its
strict transfer format.

The constructor spelling uses ordinary attribute-call syntax. An existing
value binding or user-defined type takes precedence over the built-in
constructor.
