---
title: os.path basename / dirname / normpath / expanduser / realpath / relpath aligned to posixpath, and variadic path_join
status: Accepted
issue: 2028
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# os.path posixpath alignment (epic #2011, PR2)

The `os.path_*` helpers diverged from CPython `posixpath` on several inputs, and
`basename` / `dirname` disagreed with Zap's own `os.path_split`. This aligns
them.

## Decisions

- **`basename` / `dirname` now equal `posixpath` and `os.path_split`** — this
  **supersedes the "Not basename/dirname" paragraph of D-0219**, which recorded
  the old POSIX-command semantics as deliberate. Now `basename("a/b/") == ""`,
  `dirname("a") == ""`, `dirname("//") == "//"`, `dirname("/") == "/"`, so
  `(path_dirname, path_basename) == path_split`. (This is a behaviour change to a
  shipped function; the old results were the papercut the issue reported.)
- **`normpath` keeps the POSIX double-slash root:** `normpath("//a") == "//a"`;
  three or more leading slashes collapse to one.
- **`expanduser`** expands `~user` via the password database and falls back to
  the password database when `HOME` is unset; the home directory's trailing
  slashes are stripped before the remainder is appended (`"~/x"` with
  `HOME="/h/"` is `/h/x`, not `/h//x`).
- **`realpath` gains `strict` (default `False`).** Non-strict never raises: it
  resolves the longest existing prefix and re-appends the missing remainder
  lexically (CPython `posixpath.realpath`). `strict=True` keeps the previous
  raise-on-failure behaviour. An embedded NUL still raises `ValueError`
  regardless of `strict`.
- **`relpath`** raises `ValueError` on an empty `path` (CPython).
- **`path_join` is variadic** (CPython `posixpath.join`): at least two
  arguments, folded left pairwise, an absolute later operand resetting the
  join. It is positional-only (no keyword row); argument typing is tracked by
  #1785.

## Tests

Golden `os_path_posix_2028_2029` (table-driven over empty, `/`, `//`, `///`,
trailing slashes, `.` / `..`, variadic join, `relpath` empty-path error,
`realpath` strict/non-strict, `expanduser` via a controlled `HOME`);
`seam_kwargs` cases; the pure functions were validated against `posixpath` on
CPython 3.13.
