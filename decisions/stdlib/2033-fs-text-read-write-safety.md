---
title: fs text reads validate UTF-8 and writes return the byte count
status: Accepted
issue: 2033
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# fs text-read validation + write byte counts (epic #2011, PR3)

`fs.read_file` returned a `str` that could hold invalid UTF-8, `fs.write_file` /
`write_bytes` / `append` returned `()` (so `int64 n = fs.write_file(...)` was a
`ZAP4001`), and the write helpers ignored `close`, so an error reported only at
close (NFS / quota) was silent and a raising write leaked the descriptor.

## Decisions

- **Text reads are validated.** `fs.read_file` (and `fs.lines`, which reads
  through it) now validate the whole-file buffer as strict UTF-8 (RFC 3629 —
  rejecting overlong encodings, surrogates and code points above U+10FFFF) and
  raise a catchable **`ValueError`** on invalid input, rather than handing back a
  corrupt `str`. This is the same fault `str(bytes)` raises for ill-formed input;
  binary data is read with `fs.read_bytes`. (No new exception type is introduced;
  CPython's `UnicodeDecodeError` is a `ValueError` subclass.)
- **Writes return the byte count.** `fs.write_file`, `fs.write_bytes` and
  `fs.append` now return `int64` — the number of bytes written — so
  `n = fs.write_file(path, data)` works, matching Python's
  `Path.write_text` / `write_bytes`.
- **No lost errors, no leaked descriptors.** All three (and the existing
  `fs.write_atomic`) surface a `close` failure as `OSError`, and close the
  descriptor on the write-error path before raising (previously a raising write
  skipped the caller's `close`). `fs.write_atomic` additionally fsyncs before the
  rename and leaves the old target in place (removing its temp file) when the
  fsync / close fails — already landed under #2018/#2033.

## Deferred to the io file-object model (NOT done here)

Universal-newline translation on text reads (`\r\n` → `\n`) and the
`encoding=` / `errors=` / `newline=` keywords are the io reader's concern
(#1798 / #1796) — they belong with the `open()` file-object model, which is
outside the fs epic. `fs.read_file` therefore still returns bytes verbatim once
they are valid UTF-8 (no newline translation). Recorded in
`docs/PYTHON_DIFFERENCES.md`; #1796 will fold the fs validation into the shared
io decode path.

## Compatibility

Changing the three writers from unit to `int64` is backward-compatible: every
existing call is a statement that discards the value. The validation turns a
previously-silent corruption into a catchable error at the read site.
