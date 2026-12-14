---
title: fs.which and fs.disk_usage; shutil archive functions not provided
status: Accepted
issue: 2034
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# fs.which / fs.disk_usage; archive functions deferred (epic #2011, PR3)

`fs.which`, `fs.disk_usage` and the shutil archive functions were all missing
(`ZAP3003`), forcing programs to shell out to `which` / `df` / `tar`.

## Decisions

- **`fs.which(cmd, mode=os.F_OK|os.X_OK, path="") -> ?str`** (Python
  `shutil.which`). Returns the full path of the first match, or `None`.
  - A `cmd` containing a path separator is tested directly (no PATH search).
  - Otherwise each directory of `path` (empty => `$PATH`; `$PATH` unset =>
    `os.defpath`) is tried in order; the first entry that exists, is not a
    directory, and satisfies `mode` (via `access`) wins. An empty PATH entry
    means the current directory (CPython behaviour).
  - On Windows the current directory is searched first (cmd.exe) and the
    `PATHEXT` extensions are appended when `cmd` has no extension.
  - The NULL-returning runtime is wrapped in the niche `Optional[str]`, exactly
    like `os.getenv` (no separate None sentinel).
- **`fs.disk_usage(path) -> DiskUsage`** (Python `shutil.disk_usage`). The
  prelude `DiskUsage` value struct carries `total` / `used` / `free` in bytes,
  built from one `statvfs` snapshot (Windows `GetDiskFreeSpaceExW`). `used` is
  `total - free` (counting superuser-reserved space as used), matching CPython.
- **Archive functions are NOT provided.** `shutil.make_archive`,
  `unpack_archive`, `get_archive_formats` and `get_unpack_formats` need tar/zip
  support that the stdlib does not have yet. They are deliberately omitted
  (calling them is `ZAP3003`) and tracked as a **linked follow-up of epic
  #2011**. Any future extraction MUST reject entries that escape the destination
  (the acceptance note on #2034). Recorded in `docs/PYTHON_DIFFERENCES.md`.

## Notes

- `shutil.get_terminal_size` / `shutil.chown` are tracked with their `os`
  counterparts (#1784 / #1780), not here.
- `which`'s `mode` stays a positional-friendly `int` kwarg built from the `os`
  access constants; it is not promoted to a flag enum.
