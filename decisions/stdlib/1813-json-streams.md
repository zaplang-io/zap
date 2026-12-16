---
title: JSON streams, prefix decoding, and byte input
status: Accepted
issue: 1813
pr: 2501
date: 2026-12-16
domain: stdlib
---

# JSON streams, prefix decoding, and byte input

`json.load` accepts `File`, `TempFile`, `io.reader` and `LineReader`.
A binary file uses the byte-input rules. `json.dump` accepts text
`File` and `TempFile` objects and `io.writer` objects. Stream functions
propagate read and write errors, use the same options as their string
counterparts, and leave closing and flushing to the caller.

`json.raw_decode` accepts `str` and starts at the given character index.
Leading whitespace at the given position is an error. The returned end
index excludes trailing whitespace or data. Each call validates and
counts only the decoded document; locating the start index scans the
bytes before it, because a Zap string has no character index.

Byte input accepts UTF-8 with an optional initial BOM. Invalid UTF-8
raises `UnicodeDecodeError` with CPython's message. A `str` that starts
with a BOM raises CPython's `Unexpected UTF-8 BOM` decode error. This covers both
`bytes` and mutable `bytearray` inputs. Bytearrays are snapshotted before
creating a scanner. UTF-16 and UTF-32 require explicit conversion.
