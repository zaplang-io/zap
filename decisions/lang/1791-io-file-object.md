---
title: open() returns a File object (text/binary read+write, with, iteration)
status: Accepted
issue: 1791
pr:
date: 2026-12-14
domain: lang
supersedes: 1388-open-builtin
superseded-by:
---

# `open()` returns a `File` object

**Status:** Accepted

## Decision

`open()` returns a prelude **`File`** object — not a raw `int64` fd — giving the
full file surface CPython programs expect. This supersedes
[1388-open-builtin](1388-open-builtin.md) (D-0247), which defined `open` as sugar
returning the `io.open` fd. The low-level `io.open(path, mode) -> int64` fd and
the `io.read`/`io.write`/`io.close_fd` family are **unchanged** — `open` is now
the high-level object, `io.open` the raw descriptor.

Surface (closing #1791, #1796, #1798, #1794):

- **`open(path, mode="r", *, encoding="utf-8", errors="strict", newline=None)`**
  returns a `File`. `mode` is the stdio-style string `r`/`w`/`a` with optional
  `+` (update) and `b` (binary). `encoding`/`errors`/`newline` are keyword-only.
- **`open` is a built-in, not a prelude `def open`.** The sema/lower built-in
  applies the surface above and forwards to a prelude *factory* function
  `__zap_open(path, mode, encoding, errors, newline) -> File` (the same
  delegation `zlib.compressobj` uses for `__zlib_compressobj`). This matters for
  correctness, not just style: a top-level prelude function named `open` is
  emitted as a global `open` symbol that **interposes libc `open()`**, so any
  program that links OpenSSL (TLS, hashlib, …) or otherwise opens a file from C
  crashes when that C call lands in Zap's `open`. Routing through `__zap_open`
  means no `open` symbol is ever emitted. (A *user-defined* top-level `def open`
  still collides with libc — a general codegen hazard tracked separately.)
- **Text files** (no `b`) read and write `str`: `read(size=-1)`,
  `readline(size=-1)`, `readlines(hint=-1)`, `write(str) -> int` (character
  count), `writelines(list[str])`, and `for line in f`. Bytes are validated
  against `encoding` and the `errors` policy; a code point is never split across
  the 8 KiB buffer boundary.
- **Binary files** (a `b` in the mode) read and write raw `bytes` via
  `read_bytes(size=-1) -> bytes` and `write_bytes(bytes) -> int`. This is the
  *separate typed binary surface* #1796 asks for: a single `File` type whose
  text and binary methods are distinct, rather than `open` returning two
  different static types by mode (impossible under Zap's static typing, since the
  mode is a runtime string).
- Common to both: `seek(offset, whence=0) -> int`, `tell() -> int`, `flush()`,
  `close_()`, `closed() -> bool`, `fileno() -> int`, `isatty() -> bool`, the
  `name`/`mode` fields, `with open(...) as f:` (auto-close on scope exit, even on
  unwind, via D-0069), and `for line in f` (D-0048 iteration over text lines).
- **`close` is a reserved word** (channel close), so the close method is spelled
  **`close_`** — the trailing-underscore convention `Writer`/`Event` already use.

### Semantics (#1796 / #1798 / #1794)

- **Encoding / errors.** `encoding` is one of `utf-8` (default), `ascii` or
  `latin-1`; `errors` is `strict` (default, invalid input raises
  `UnicodeDecodeError`), `replace` (U+FFFD) or `ignore` (drop). A text read never
  produces a `str` holding invalid UTF-8.
- **Universal newlines.** `newline=None` (the default) folds `\r\n` and lone `\r`
  to `\n` on read, carrying a pending `\r` across read calls; `newline=""` does no
  translation; `"\n"`/`"\r\n"`/`"\r"` select a specific terminator (and, on
  write, expand `\n` to `\r\n`/`\r`). `read(size)` on a text file counts
  **characters**; `read_bytes(size)` counts **bytes**.
- **Negative size** reads to end of file; **EOF is not sticky** — a later read
  retries the descriptor, so a follow (`tail -f`) loop works.
- **`a`/`a+`** start positioned at end of file; a new file is created `0666`
  reduced by the umask (not `0644`); every file is opened **close-on-exec**
  (`O_CLOEXEC`) so a child process does not inherit it; opening a **directory**
  raises `IsADirectoryError` from `open`, not at the first read.
- **Error model.** An operation on a **closed** file raises `ValueError` (CPython
  "I/O operation on closed file"); a **wrong-direction** operation (reading a
  write-only file, a text read on a binary file, a binary read on a text file,
  writing a read-only file) raises **`io.UnsupportedOperation`**.

### New exception types

- **`UnicodeDecodeError`** ⊂ `ValueError` (CPython flattens `UnicodeError` here).
- **`UnsupportedOperation`** (also spellable `io.UnsupportedOperation`) ⊂
  `ValueError`. CPython makes it both `OSError` and `ValueError`; Zap's
  single-parent model places it under `ValueError`, the class the closed-file /
  wrong-mode faults already use.

Both are catchable as `ValueError` and `Exception`, so pre-existing handlers
keep working.

## Rationale

- **Why a `File` object at all.** The fd-only model (#1791) had no `with`, no
  iteration, no methods, and silently read the wrong file once an fd number was
  reused. Reading *and* writing one file needed three separate wrappers with
  independent buffers. A single object with one buffered backing fixes all of it.
- **Why one `File` type, not `TextFile` + `BinaryFile`.** `open`'s mode is a
  runtime string, so a statically-typed `open` cannot return different types by
  mode. A single `File` with a text surface (`read`/`write`, `str`) and a binary
  surface (`read_bytes`/`write_bytes`, `bytes`), enforced at runtime
  (`UnsupportedOperation` on the wrong one), gives the separate-binary-surface
  #1796 wants without a dependent return type.
- **Why write-through writes.** A separate write buffer over the same fd would
  desynchronise from the read position on an update-mode file. Each `write` does
  a full `write(2)`, so `seek`/`tell`/`read` stay coherent; `flush` is then only
  the closed-file check.
- **Why keep `io.open`.** Low-level fd code (and `print(file=fd)`) still wants a
  raw descriptor; `io.open` + `io.read`/`io.write`/`io.close_fd` is unchanged.
- **Why supersede 1388.** 1388 deliberately left the object as a follow-up and
  returned the fd; this is that follow-up. It is a breaking change to `open`'s
  return type (fd → `File`); the fd path moves to `io.open`.

## Consequences

- Programs that did `int64 f = open(p)` must use `io.open(p, mode)` for the raw
  fd; `open` now yields a `File`.
- The runtime file object is a single pointer-free handle (buffer inline) backing
  the `io._file_*` flat entry points the prelude `File` dispatches to; it is
  reused by `fs.temp_file` / `fs.temporary_file` (#2434) and by `fs.read_file` /
  `Path.read_text` (#2433, which route text reads through the same decode path).
- Supported encodings are `utf-8`/`ascii`/`latin-1` for v1; other codecs are a
  follow-up. `tell`/`seek` on a text file use raw byte offsets (not CPython's
  opaque cookies) — recorded in `docs/PYTHON_DIFFERENCES.md`.
- On write, `newline=None` writes `\n` verbatim (it does not apply `os.linesep`),
  for deterministic cross-platform output — a documented divergence.

<!-- Supersedes [lang/1388-open-builtin](1388-open-builtin.md). -->
