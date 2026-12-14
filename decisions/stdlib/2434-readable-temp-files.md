---
title: Readable temp files — TempFile read-back, temporary_file, SpooledTemporaryFile
status: Accepted
issue: 2434
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# Readable temp files

**Status:** Accepted

## Decision

Built on the io file-object model
([1791-io-file-object](../lang/1791-io-file-object.md)):

- **`fs.temp_file(..., binary=False)`** now returns a `TempFile` backed by a
  read+write **file handle** (the mkstemp fd is `O_RDWR`), so it can be **read
  back and sought**, not only written. A text temp file (`binary=False`, the
  default) keeps the D-0242 str `write` plus new `read`/`readline`/`seek`/`tell`;
  a binary one (`binary=True`) uses `write_bytes`/`read_bytes` (binary read+write,
  matching `NamedTemporaryFile`). `delete=True` still unlinks on close.
- **`fs.temporary_file(binary=True)`** → a `File`: an **unnamed** auto-deleted
  temp file (CPython `tempfile.TemporaryFile`). mkstemp then unlink immediately;
  the open fd keeps the inode alive and the OS reclaims it on close. `name` is
  empty (there is no path).
- **`spooled_temp_file(max_size=65536)`** → a `SpooledTemporaryFile`: an
  in-memory binary temp file (a growable `bytearray` with its own read cursor)
  that **spills to disk** — an unnamed `fs.temporary_file` — once it exceeds
  `max_size` bytes, or on explicit `rollover()`. `rolled()` reports whether it
  has spilled.

## Rationale

All three need a readable, seekable file handle, which only arrived with #1791.
Backing `TempFile` with the file handle (not the write-only `Writer`) adds
read-back without a one-off fs-local implementation. `binary` defaults to `False`
on `temp_file` for back-compat with D-0242's str `write`; `temporary_file`
defaults `True` to match CPython's `w+b`.

## Consequences

- `TempFile` gains `read`/`readline`/`read_bytes`/`write_bytes`/`seek`/`tell`;
  the wrong-surface call (e.g. `read_bytes` on a text temp file) raises
  `io.UnsupportedOperation`, as for `File`.
- The default `temp_file` stays **text** (a divergence from CPython's binary
  `NamedTemporaryFile` default), recorded in `docs/PYTHON_DIFFERENCES.md`; pass
  `binary=True` for the CPython-matching binary file.
- `SpooledTemporaryFile` is binary-only (CPython's default); its constructor is
  the prelude function `spooled_temp_file`.
