---
title: tarfile bundled module — ustar read/write with GNU long names
status: Accepted
issue: 2439
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# tarfile bundled module (archive-formats epic #2442, under #2011)

Zap had no tar container anywhere in the stdlib, blocking the shutil archive
functions (#2432) and `gztar`.

## Decision

Ship `tarfile` as a **pure-Zap bundled module**
(`crates/driver/stdlib_zap/tarfile.zap`, D-0081 extension — the `serde` /
`pathlib` precedent), built and parsed entirely in memory, reusing the existing
compression and filesystem surface. No new runtime C.

- **Container:** POSIX `ustar` (magic `ustar\0`, version `00`), 512-byte blocks,
  NUL/space-terminated octal numeric fields, header checksum over the 512 bytes
  with the checksum field read as spaces, two zero blocks terminating.
- **Entry types:** regular file (`0`), directory (`5`), symlink (`2`). Hard
  links (`1`) and other special types are read-skipped. Symlinks are stored as
  SYMTYPE with their target and are **not** followed on write; they are recreated
  with `os.symlink` on extract.
- **Long names:** names or link targets longer than 100 bytes use the **GNU**
  `L` / `K` long-name/long-link extension records (a `././@LongLink` header whose
  data carries the full value). GNU — not PAX — was chosen for a simpler,
  byte-stable encoding that round-trips through GNU tar and bsdtar.
- **Compression:** `"w:gz"` / `"r:gz"` route the whole archive through the
  existing `gzip.compress` / `gzip.decompress` (RFC 1952, #2418). `"w:bz2"` /
  `"w:xz"` raise a catchable `TarError` (no bzip2/lzma — #2441).
- **Preservation:** mode (`& 0o7777`) and mtime are captured from `fs.lstat` on
  write and re-applied with `os.chmod` / `os.utime` on extract; directory
  metadata is re-applied deepest-first so child writes do not bump a parent's
  mtime.
- **Security (mandatory):** `extract` / `extractall` reject any member whose
  resolved location escapes the destination — absolute names, drive-letter
  names, and `..` traversal — and any symlink whose target escapes. Members are
  validated up front so a hostile entry aborts the whole extraction before a
  byte is written (fail-closed).
- **Surface:** `tarfile.open(name, mode="r") -> TarFile`, `TarInfo`,
  `add(name, arcname="")` (recursive, sorted), `addfile(member, data=b"")`,
  `getmembers` / `getnames` / `getmember` / `extractfile`, `extract` /
  `extractall`, and `close_`. The handle is a `with`-manager (`__enter__` /
  `__exit__`). The explicit finisher is spelled **`close_`** because `close` is a
  Zap keyword (the stdlib Writer/TempFile convention).

## Rationale

A bundled pure-Zap module avoids a large body of runtime C and its
merge-queue-only landmines, and tar's all-ASCII-octal header needs no binary int
packing. GNU long names are materially simpler to emit byte-correctly than PAX's
length-prefixed key/value records, and both GNU tar and bsdtar read them. The
in-memory model keeps v1 small; streaming is a future refinement.

## Consequences

- `gztar` in shutil (#2432) is unblocked (tar bytes piped through `gzip`).
- Archives are built in memory and flushed on `close_`; very large archives are
  bounded by memory in v1 (documented in PYTHON_DIFFERENCES).
- `bztar` / `xztar` remain deferred (#2441); hard links are read-skipped.
- The `close_` spelling and the in-memory / GNU-long-name choices are recorded
  in [docs/PYTHON_DIFFERENCES.md](../../docs/PYTHON_DIFFERENCES.md).

<!-- Related: stdlib/2440-zipfile-bundled-module.md, stdlib/2432-shutil-archive-api.md -->
