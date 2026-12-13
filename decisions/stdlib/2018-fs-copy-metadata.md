---
title: fs copy/move/copytree preserve permissions and timestamps; write_atomic keeps the target's mode and writes through a symlink
status: Accepted
issue: 2018
pr:
date: 2026-12-12
domain: stdlib
supersedes:
superseded-by:
---

# fs copy metadata

**Status:** Accepted

## Decision

- `fs.copy` preserves the source's permission bits; `fs.copy2` and `fs.copytree`
  (and the cross-device `fs.move`) also preserve the access/modification
  timestamps. `fs.copyfile` copies contents only (no mode). `fs.copymode` /
  `fs.copystat` copy the metadata alone.
- New files created by `fs.write_file` / `fs.write_bytes` / `fs.append` use
  `0o666` reduced by the umask (the `open(2)` default), not a hard-coded `0o644`.
- `fs.write_atomic` keeps the **existing** target's permission bits (it no longer
  leaves the file owner-only `0o600`); a new target gets `0o666 & ~umask`. When
  the target is a symlink to an existing file, `write_atomic` resolves the link
  and renames over the real file, so the **link is preserved** pointing at the
  updated content rather than being replaced by a regular file. A failed `fsync`
  leaves the old target in place and removes the temp (the data never reached
  disk, so it is not renamed into place).

## Rationale

`shutil.copy` copies mode; `copy2` (the default of `copytree` and `move`) also
copies timestamps. Zap previously dropped all of it — a `0o755` script copied
back as `0o644`, a moved symlink became a regular file, and `write_atomic`
(documented as the safe replacement for `write_file`) silently made a shared
config owner-only because the temp file was created `0o600` and renamed over the
target. Matching `shutil`/`open(2)` here is table stakes for a filesystem module.

Writing *through* a symlink (rather than replacing it) was chosen for
`write_atomic` because its whole purpose is to update a file in place safely; a
tool that atomically rewrites `./config` where `config` is a symlink into
`/etc/...` should update the pointed-at file, as `write_file` would, not silently
break the link.

## Consequences

- The copy core takes a flags word (`PRESERVE_MODE` / `PRESERVE_TIMES`) and
  `fchmod`s to the exact source bits after creating the destination (O_CREAT's
  mode is masked by the umask). Timestamps use `utimensat` (POSIX, sub-second) /
  `_utime` (Windows, whole seconds).
- `write_atomic` now sets the final mode on the temp before the rename and checks
  `fchmod` / `fsync` / `close`, cleaning up the temp on any failure.
- The new-file creation-mode change should converge with io.open's creation
  permissions when **#1794** (open, still open) is settled; this ADR settles only
  the `fs` surface.

Data-safety (same-file / special-file) is [2016](2016-fs-copy-data-safety.md).
