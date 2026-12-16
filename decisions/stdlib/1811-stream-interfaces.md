---
title: Stream interfaces TextWriter / TextReader / BinaryWriter / BinaryReader; print(file=) takes any TextWriter
status: Accepted
issue: 1811
pr:
date: 2026-12-16
domain: stdlib
supersedes:
superseded-by:
---

# Stream interfaces (#1811)

**Status:** Accepted

## Decision

- **Four small structural interfaces** in the prelude:
  `TextWriter { write(str) -> int64; flush() }`,
  `TextReader { read(int64) -> str; readline(int64) -> str }`,
  `BinaryWriter { write_bytes(bytes) -> int64; flush() }`,
  `BinaryReader { read_bytes(int64) -> bytes }`. Zap interfaces are
  structural, so any struct with these methods conforms — a function can take
  "somewhere to write" without naming a concrete type.
- **Conformers.** `File` and `fs.temp_file` (all four), `Writer` (TextWriter),
  `StdStream` from `sys.stdout()` / `sys.stderr()` (TextWriter, BinaryWriter),
  `LineReader` from `sys.stdin()` / `fs.open_reader` / `io.lines`
  (TextReader; it gains `read(size)` / `readline(size)`, byte-counted),
  `StringIO` (TextWriter, TextReader), `BytesIO` and `SpooledTemporaryFile`
  (BinaryWriter, BinaryReader), and user types.
- **`print(..., file=X)`** accepts an `int` fd (unchanged) or any TextWriter
  (a conforming struct or a `TextWriter` value). The rendered text goes through
  one `X.write(text)` call — so an `io.writer`'s own buffer keeps the ordering
  of what it receives — and `flush=True` calls `X.flush()`. Interface values
  dispatch through the itable; concrete structs call their method directly.
- **Buffering control.** `io.DEFAULT_BUFFER_SIZE` (8192) names the read-buffer
  size. `open(buffering=...)` is validated (#1793) and every value behaves the
  same because `File` writes are write-through; `io.writer` keeps its fixed
  8 KiB queue. There is no `reconfigure(line_buffering=...)`.
- **Not provided:** Python's `IOBase` / `RawIOBase` / `BufferedIOBase` /
  `TextIOBase` hierarchy and the `FileIO` / `BufferedReader` /
  `BufferedWriter` / `BufferedRandom` / `BufferedRWPair` / `TextIOWrapper`
  layer classes. One `File` type covers them (decision 1791); interfaces
  express the substitutability those base classes provide.

## Rationale

Small interfaces need only the methods every stream really has, so each type
conforms without stubs that raise `UnsupportedOperation`. Binary streams use
`read_bytes` / `write_bytes` because a Zap struct cannot have both
`write(str)` and `write(bytes)`. `BytesIO` therefore offers both the CPython
names (`read` / `write`) and the binary-interface aliases.
