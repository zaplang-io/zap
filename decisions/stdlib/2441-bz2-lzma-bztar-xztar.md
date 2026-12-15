---
title: bz2 / lzma modules and the bztar / xztar archive formats
status: Accepted
issue: 2441
pr:
date: 2026-12-15
domain: stdlib
supersedes:
superseded-by:
---

# `bz2` / `lzma` modules and `bztar` / `xztar`

**Status:** Accepted

## Decision

Add two one-shot compression modules, modelled on `zlib`/`gzip`, and wire the two
remaining `shutil` archive formats on top:

- **`bz2`** (system libbz2, linked `-lbz2`): `bz2.compress(data, compresslevel=9)
  -> bytes`, `bz2.decompress(data) -> bytes`.
- **`lzma`** (system liblzma, linked `-llzma`): `lzma.compress(data, preset=6) ->
  bytes` (the `.xz` container), `lzma.decompress(data) -> bytes`.
- **`bztar`** (tar + bzip2) and **`xztar`** (tar + lzma/xz) in the bundled
  `tarfile` (modes `r:bz2`/`w:bz2`/`r:xz`/`w:xz`) and `shutil` (`make_archive` /
  `unpack_archive` / `get_archive_formats` / `get_unpack_formats`), closing
  #2441. The deferral note in `docs/PYTHON_DIFFERENCES.md` is removed.

Backend linkage follows the `zlib` precedent (#853): `-lbz2` / `-llzma` are
linked, and `<bzlib.h>` / `<lzma.h>` compiled, only when the program's import
graph reaches a `zap_bz2_*` / `zap_lzma_*` seam (`BackendUse`); otherwise the
entry points are `-DZAP_NO_BZ2` / `-DZAP_NO_LZMA` stubs. The CI toolchain image
(`CI_DOCKER_IMAGES/`), the `Dockerfile`, the devcontainer and the Windows mingw
dep list gain `libbz2-dev` / `liblzma-dev` (`bzip2` / `xz` on mingw).

## Rationale

The archive epic #2442 shipped `zip`/`tar`/`gztar` and deferred `bztar`/`xztar`
for want of a bzip2/lzma compressor (the no-workarounds rule forbade writing one).
Binding the system libraries — exactly as `zlib`/`gzip` bind libz — provides the
compressors cleanly, after which the tar container already built for `gztar`
serves `bztar`/`xztar` by swapping the whole-archive codec.

## Consequences

- **Error class.** A corrupt/truncated stream or bad level raises a catchable
  `ValueError`, not CPython's `OSError` (bz2) / `lzma.LZMAError`. Dedicated
  `bz2`/`lzma` error classes are a possible follow-up; `ValueError` keeps the
  unpack paths catchable today. Recorded in `docs/PYTHON_DIFFERENCES.md`.
- **One-shot only** for v1 (no streaming `BZ2Compressor` / `LZMAFile` objects,
  no `bz2.open`); the archive formats need only whole-buffer compress/decompress.
  Streaming objects are a follow-up, mirroring how `zlib.compressobj` followed the
  one-shot `zlib.compress`.
- **Size limit.** libbz2's one-shot API is 32-bit, so a bz2 buffer over 4 GiB
  raises; lzma has no such limit.
- **CI dependency.** The full-LLVM and Windows legs cannot link a bz2/lzma
  program until the prebuilt `ghcr.io/zaplang-io/zap-ci` image is rebuilt with the
  new dev libraries; the gate keeps every other program building without them.
