---
title: os one-syscall Stat snapshot, lstat/fstat and richer DirEntry
status: Locked
issue: 1781
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `os` one-syscall `Stat` snapshot, `lstat`/`fstat` and richer `DirEntry`

**Status:** Locked

## Decision

Complete the `Stat` / `DirEntry` surface (closing #1781), keeping `Stat` and
`DirEntry` shared between `os` and `fs`:

- **One snapshot syscall.** `os.stat(path, follow_symlinks=True)`,
  `os.lstat(path)` and `os.fstat(fd)` each take a single `stat`/`lstat`/`fstat`
  snapshot through an opaque runtime handle; every field is then read back from
  that one snapshot by infallible getters (the handle pattern, so there is no
  TOCTOU window between field reads and no repeated syscalls). `follow_symlinks`
  is a trailing optional `bool` and is the only difference between `stat` and
  `lstat`.
- **New `Stat` fields.** In addition to the existing `size`, `mode`, `mtime`,
  `is_dir`, `is_file`, `is_symlink`, `Stat` gains `atime`, `mtime_ns`,
  `ctime_ns`, `atime_ns`, `ino`, `dev`, `nlink`, `uid` and `gid`. Timestamps are
  **integer seconds** (`mtime`, `atime`) plus **separate integer-nanosecond**
  fields rather than CPython's lossy float `st_atime`.
- **`Stat.is_symlink` reflects the stat performed.** `lstat(path).is_symlink`
  reports whether `path` itself is a link; `stat(path).is_symlink` follows the
  link first and so is `False` for a link to a regular file.
- **Richer `DirEntry`.** `DirEntry` gains a `path` field, an `is_symlink` field,
  and the methods `stat()` (→ `fs.stat(self.path)`) and `inode()` (→
  `fs.lstat(self.path).ino`).

## Rationale

- **A snapshot, not live fields.** Reading each `Stat` field with its own
  syscall would let the file change between reads (size from one instant, mtime
  from another). Taking one `stat` and caching the struct behind a handle makes
  every field consistent, matches CPython's `os.stat_result` (a frozen snapshot),
  and reuses the handle/getter lowering the module already uses for
  `os.uname` / `os.get_terminal_size`.
- **Integer seconds + explicit `*_ns`, not a lossy float.** CPython's float
  `st_mtime` cannot represent a nanosecond mtime exactly past ~2^53 ns; CPython
  itself added `st_mtime_ns`. Zap exposes only the exact integer forms: whole
  seconds for the common case and `*_ns` when full resolution is needed. No float
  timestamp is offered, so there is no silent precision loss to warn about.
- **`is_symlink` follows the performed stat.** This is the behaviour a caller
  expects from the call they made: `lstat` is precisely "tell me about the link",
  `stat` is "tell me about the target". Carrying a link bit that ignored
  `follow_symlinks` would be surprising. No existing golden relied on the prior
  (always-lstat) behaviour.
- **`DirEntry.path`/`stat()`/`inode()`.** `os.scandir` entries are most useful
  when they can be `stat`-ed without rebuilding the path by hand; `path` and the
  two methods mirror CPython's `os.DirEntry.path` / `.stat()` / `.inode()`.
