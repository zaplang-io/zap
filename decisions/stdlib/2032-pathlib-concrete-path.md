---
title: pathlib.Path filesystem methods — iterdir / glob / mkdir / touch / unlink / read_text and friends
status: Accepted
issue: 2032
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# pathlib concrete Path (epic #2011, PR2)

The filesystem half of the path object (#2032, depends on #2030), built on the
corrected `fs` / `os` primitives (the PR2 `glob`, PR1's `makedirs` / `rmtree`).

## Decisions

- **The same `PurePath` value type carries the filesystem methods** (Zap unifies
  pure and concrete in v1 — there is no separate `Path` subclass). Methods that
  return a path return a `PurePath`; the rest return `str` / `bytes` / `Stat` /
  `bool` / `list`.
- **Methods:** `exists`, `is_file`, `is_dir`, `is_symlink`, `stat`, `lstat`,
  `samefile`; `iterdir` (→ `list[PurePath]`), `glob`, `rglob`; `mkdir(mode,
  parents, exist_ok)`, `rmdir`, `unlink(missing_ok=False)`, `touch(mode,
  exist_ok=True)`, `rename`, `replace`, `chmod`, `symlink_to`, `hardlink_to`,
  `readlink`; `read_text`, `write_text`, `read_bytes`, `write_bytes`;
  `absolute`, `resolve` (non-strict `realpath`), `expanduser`. `cwd()` / `home()`
  are module functions.
- **Composed from existing seam primitives — no new runtime surface.** `touch`
  is `os.open(O_CREAT…)` + `os.close` (plus `os.utime` to bump an existing
  file's times); `unlink(missing_ok=True)` swallows `FileNotFoundError`; `cwd`
  is `os.getcwd`; `home` is `os.path_expanduser("~")`.
- **Deferred (documented):** `walk` (needs the iterator protocol, #1031); the
  3.14 `copy` / `copy_into` / `move` / `move_into`; and an `open()` returning a
  file object (Zap has no file-object value here — use `read_text` /
  `write_bytes` or the `io` surface). `sameopenfile` / `samestat` are not
  provided (see #2029).

## Tests

Golden `pathlib_2030_2032` (mkdir with parents/exist_ok, touch, iterdir, glob,
read/write text + bytes, rename, unlink with missing_ok idempotence) over a
mkdtemp tree.
