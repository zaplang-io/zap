---
title: io.StringIO and io.BytesIO — in-memory streams with CPython semantics, runtime-backed
status: Accepted
issue: 1809
pr:
date: 2026-12-16
domain: stdlib
supersedes:
superseded-by:
---

# `io.StringIO` / `io.BytesIO` (#1809)

**Status:** Accepted (implementation in runtime C, by maintainer decision).

## Decision

- `io.StringIO(initial_value="", newline="\n")` and
  `io.BytesIO(initial_bytes=b"")` return prelude `StringIO` / `BytesIO`
  objects over a native buffer (`os_fs.inc.c`). The buffer is `malloc`'d; the
  handle is a pointer-free object under its own type descriptor (never
  evacuated) whose finalizer frees the buffer.
- **Surface.** `read` / `readline` / `readlines` / `write` / `writelines` /
  `seek` / `tell` / `truncate` / `getvalue` / `flush` / `close_` / `closed` /
  `readable` / `writable` / `seekable` / `isatty`, iteration and `with`.
  `BytesIO` adds `read1` and the `read_bytes` / `write_bytes` aliases that
  make it a BinaryReader / BinaryWriter (#1811). Both work with
  `print(file=...)` (StringIO) and anywhere a stream interface is accepted.
- **Semantics follow CPython 3.13.** StringIO positions count characters (the
  buffer holds code points); the five newline modes translate on write and
  split lines as CPython's StringIO does; nonzero cur / end relative seeks
  raise `OSError`; a negative absolute seek or size raises `ValueError`.
  BytesIO positions count bytes; relative seeks clamp at 0. Seeking past the
  end and writing pads with `\0`. `truncate` never extends and keeps the
  position. After `close_()` every operation raises `ValueError` (StringIO's
  `flush` excepted, as in CPython). `readlines(hint)` stops once the total
  exceeds (StringIO) or reaches (BytesIO) the hint, as in CPython.
- **Not provided:** `BytesIO.getbuffer()` (Zap has no `memoryview`) and
  `readinto()`; `BytesIO(bytearray)` (pass `bytes(b)`).

## Rationale

The maintainer chose a runtime implementation over a prelude one: positions
are code-point indices into a UCS-4 buffer, so `seek` / `read(n)` / `truncate`
cost O(1) / O(n), with no repeated UTF-8 scanning.
