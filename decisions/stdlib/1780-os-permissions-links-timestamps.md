---
title: os permissions, ownership, links and timestamps
status: Locked
issue: 1780
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `os` permissions, ownership, links and timestamps

**Status:** Locked

## Decision

Add the POSIX permission / ownership / link / timestamp calls to the `os`
module, closing #1780 (part of the `os` Python-parity epic #1776):

- `os.chmod(path, mode)` — set the permission bits exactly (independent of the
  umask).
- `os.access(path, mode) -> bool` — test accessibility. It **never raises**: any
  failure, a missing path included, is `False`. The mode flags `os.F_OK`,
  `os.R_OK`, `os.W_OK` and `os.X_OK` are `int64` **Zap-stable codes** (`0`/`4`/
  `2`/`1`) that the runtime translates to the host `access(2)` bits.
- `os.chown(path, uid, gid)` — change ownership.
- `os.umask(mask) -> int64` — set the file-creation mask, returning the previous
  mask.
- `os.symlink(src, dst)` / `os.link(src, dst)` — create a symbolic / hard link.
- `os.readlink(path) -> str` — read a symlink's target.
- `os.truncate(path, length)` — set a file's size.
- `os.utime(path)` sets both times to now; `os.utime(path, atime, mtime)` sets
  **whole-second** times. A 2-argument call is a **compile error** (`ZAP4025`).

All arguments are **positional**, matching the common CPython call shape; the
`dir_fd` and `follow_symlinks` keyword variants are omitted. These are POSIX in
spirit; the Windows legs map to the available CRT equivalents (`_chmod`,
`_access`, `_chsize`, `_umask`) and raise `OSError` where there is no equivalent
(`chown`, `symlink`, `readlink`, `link`).

## Rationale

- **`os.access` returns `bool`, never raises.** CPython's `os.access` collapses
  every failure to `False`; raising would make the common "does this exist / can
  I read it" probe clumsy. The accessibility question is distinct from the
  side-effecting calls (`chmod`/`chown`/…), which raise the errno-mapped
  `OSError` family like the rest of the seam (#1320).
- **Zap-stable access flags.** Exposing the host's raw `access(2)` bits would
  leak platform numbers into portable programs. `F_OK`/`R_OK`/`W_OK`/`X_OK` are
  fixed Zap codes translated in `zap_os_access`, so a cross-built program reads
  the same constants everywhere (the same policy the open flags take in #1782).
- **`utime` takes whole-second integers and rejects the 2-arg form.** CPython's
  `os.utime(path, (atime, mtime))` / `times=`/`ns=` tuple surface needs tuples and
  a float path that silently loses sub-second precision. Zap takes two explicit
  integer seconds, or none (set to now). A lone second (`os.utime(path, t)`) can
  only be a mistake — it would silently drop one of the two times — so it is a
  compile error rather than a silent reinterpretation. Sub-second `utime` is
  deferred with the rest of the nanosecond timestamp surface (`Stat` already
  exposes `*_ns` reads, #1781).
- **Positional arguments.** CPython accepts these as positional-or-keyword, but
  the `dir_fd`/`follow_symlinks` keyword machinery is out of scope for v1, so the
  Zap surface is positional-only and takes no `seam_sigs` rows.
