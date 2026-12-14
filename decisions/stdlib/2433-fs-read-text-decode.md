---
title: fs.read_file / Path.read_text route text reads through the shared io decode path
status: Accepted
issue: 2433
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# `fs.read_file` text decode (universal newlines + encoding/errors/newline)

**Status:** Accepted

## Decision

`fs.read_file(path, *, encoding="utf-8", errors="strict", newline=None)` and
`pathlib.Path.read_text(*, encoding, errors, newline)` now decode text through
the **same** io file-object decode path as `open()`
([1791-io-file-object](../lang/1791-io-file-object.md)), rather than a second
fs-local implementation:

- **Universal-newline translation by default** (`newline=None`): `\r\n` and lone
  `\r` fold to `\n`. `newline=""` disables translation.
- **`encoding`** (`utf-8` default, `ascii`, `latin-1`) and **`errors`** (`strict`
  default → `UnicodeDecodeError`, `replace`, `ignore`), keyword-only.
- Invalid input under the strict default raises **`UnicodeDecodeError`** (⊂
  `ValueError`), so the `except ValueError` behaviour #2033 established still
  catches it.

The runtime slurps the raw bytes, closes the descriptor, then decodes in memory
via the shared `zap_io_decode_buf`, so a text read on the fs surface and on an
open `File` agree byte-for-byte, and a decode fault never leaks the fd.

## Rationale

#2033 deferred this slice precisely because it belongs to the io model (#1796 /
#1798). With that model landed (#1791), routing `read_file` through it avoids the
divergence a second fs-local decoder would create, per the project's
language/io-model-first rule.

## Consequences

- `read_file` now translates universal newlines by default; code that relied on
  raw `\r\n` must pass `newline=""`.
- `fs.lines` keeps its existing byte-validated path (it strips terminators
  anyway); only the whole-file text read changed.
- Supported encodings match the io model (`utf-8`/`ascii`/`latin-1`); other
  codecs are a shared follow-up on the io decode path.
