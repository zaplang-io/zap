---
title: File positioning — truncate, seekable/readable/writable, io.SEEK_*, raw io.seek/tell/truncate
status: Accepted
issue: 1792
pr:
date: 2026-12-16
domain: stdlib
supersedes:
superseded-by:
---

# File positioning

**Status:** Accepted

## Decision

- `File` and `fs.temp_file` gain `truncate(size=None) -> int`, `seekable()`,
  `readable()` and `writable()` next to the existing `seek` / `tell`.
  `io.SEEK_SET` / `SEEK_CUR` / `SEEK_END` are `0` / `1` / `2` (equal to
  `os.SEEK_*`), and `io.DEFAULT_BUFFER_SIZE` is `8192`.
- **Buffered data.** Writes are write-through (decision 1791), so there is
  nothing to flush before a seek. A seek discards the read-ahead, and
  `SEEK_CUR` is relative to the logical position (the read-ahead is
  subtracted). `tell` reports the logical position.
- **Errors.** A whence other than 0 / 1 / 2 and a negative `SEEK_SET` position
  raise `ValueError`; a relative seek before the start raises `OSError`
  (`EINVAL`); a pipe or terminal raises `OSError` (`ESPIPE`) from `seek` and
  `tell`, and `seekable()` is `False` for it. Seeking past the end is allowed;
  a later write leaves a zero-filled gap.
- **`truncate`.** Resizes to `size`, or to the logical position when `size`
  is `None`, and returns the new size. The position does not move. Needs a
  writable file (`io.UnsupportedOperation` otherwise); a negative size raises
  `OSError` (`EINVAL`), as in CPython. Buffered read-ahead is discarded.
- **Closed file.** Every one of these raises `ValueError`.
- **Raw descriptors.** `io.seek(fd, offset, whence=io.SEEK_SET)`,
  `io.tell(fd)` and `io.truncate(fd, size) -> size` are the `io` spelling of
  `os.lseek` / `os.ftruncate` (same runtime). The buffered `io.reader` /
  `io.writer` handles are streams, not seekable files: repositioning them means
  using `File` (or the raw fd and a new reader).

## Rationale

`File` is a single type for text and binary (decision 1791), so the CPython
text/binary split in seek errors collapses to one rule: negative absolute
position is a `ValueError` everywhere, and text files allow the nonzero
relative seeks CPython forbids (their offsets are byte offsets, decision 1791).

## Consequences

Divergences are listed in `docs/PYTHON_DIFFERENCES.md` (io file objects).
