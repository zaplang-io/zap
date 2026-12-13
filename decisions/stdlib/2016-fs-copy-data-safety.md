---
title: fs.copy / copytree refuse same-file and special-file inputs instead of destroying data
status: Accepted
issue: 2016
pr:
date: 2026-12-12
domain: stdlib
supersedes:
superseded-by:
---

# fs copy data-safety

**Status:** Accepted

## Decision

`fs.copy` / `fs.copyfile` / `fs.copy2` / `fs.copytree` validate the source and
refuse destructive or hanging inputs **before** any destination is opened or
truncated:

- Copying a file onto itself — the same path, a hard link, a symlink to it, or a
  different spelling of the same path — raises `fs.SameFileError` and changes
  nothing. Identity is compared by `(device, inode)` (on Windows, the file
  handle's volume serial + file index), so every alias is caught.
- A source (or destination) that is a named pipe, socket or device node raises
  `fs.SpecialFileError` rather than blocking forever or copying a device's
  backing store.
- A directory source of `fs.copy` raises `IsADirectoryError`.
- `fs.copytree` into a sub-path of its own source excludes the output directory
  from the walk (matched by identity), so it no longer recurses into its own
  output until the path length overflows.

`fs.SameFileError` and `fs.SpecialFileError` are new exception types,
module-qualified in source (mirroring CPython's `shutil.SameFileError` /
`shutil.SpecialFileError`), both direct children of `OSError`. They carry the
offending path(s) in the `filename` / `filename2` slots but no `errno` (there is
no failing syscall).

## Rationale

The previous `zap_fs_copy_file` opened the destination with `O_TRUNC` without
comparing the two files or checking the source type, so `fs.copy("f", "f")`
silently truncated `f` to zero bytes, `fs.copytree("d", "d")` wiped every file in
`d`, and a FIFO source blocked the calling thread forever — data loss and hangs
from ordinary-looking calls. CPython's `shutil` raises in exactly these cases;
Zap's `fs` is the `shutil` analogue, so it adopts the same guards and the same
exception vocabulary. Making the two leaves `OSError` subclasses (not bare
`OSError`) lets `except fs.SameFileError` select just that case while existing
`except OSError` handlers keep working — the `FileNotFoundError` ⊂ `OSError`
precedent (#1311/#1320).

Alternatives rejected: raising a plain `OSError` with a message (loses the
ability to branch on the specific case and diverges from the `shutil` idiom);
detecting same-file by path-string comparison (misses hard links, symlinks and
spelling differences).

## Consequences

- Five sites wire the two new exception ids (zaprt.c enum + `zap_exception_parent`,
  logging id→name table, ir `exception_type_id_name`, sema `BUILTINS` /
  `is_exception_type` / `is_os_error_type`).
- The copy core is a non-raising status function so `fs.copytree` can collect
  per-entry failures (see [2021](2021-fs-copy-shutil-semantics.md)).
- The FIFO/socket/device `SpecialFileError` rows cannot be golden-tested (no
  `mkfifo` in the surface) and are covered by the runtime guard directly.

Metadata preservation is [2018](2018-fs-copy-metadata.md); the broader shutil
semantics and the aggregated `copytree` error are
[2021](2021-fs-copy-shutil-semantics.md).
