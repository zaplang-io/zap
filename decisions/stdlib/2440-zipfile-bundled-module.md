---
title: zipfile bundled module — STORE/DEFLATE read/write with CRC-32
status: Accepted
issue: 2440
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# zipfile bundled module (archive-formats epic #2442, under #2011)

The second container format; with `tarfile` it unblocks the shutil `zip` format
(#2432).

## Decision

Ship `zipfile` as a **pure-Zap bundled module**
(`crates/driver/stdlib_zap/zipfile.zap`), building and parsing the PKZIP
container in memory and reusing the existing `zlib` surface. No new runtime C.

- **Container:** local file header (`PK\x03\x04`) + data per entry, central
  directory (`PK\x01\x02`) and End Of Central Directory (`PK\x05\x06`). All
  multi-byte fields little-endian, built with `bytes([v & 0xFF, ...])`. No data
  descriptors on write (every size/CRC is known in memory); the reader takes
  sizes from the **central directory**, so it still reads archives that use data
  descriptors.
- **Compression:** `STORED` (0) and `DEFLATED` (8). DEFLATE uses raw deflate via
  `zlib.compressobj(wbits=-15)` / `zlib.decompressobj(-15)` (no zlib wrapper).
- **CRC-32:** `zlib.crc32` of each entry's uncompressed bytes, written to the
  headers and **validated on read** (a mismatch raises `BadZipFile`).
- **Permissions:** the Unix mode is stored in the high 16 bits of
  `external_attr` (with `version made by` host = Unix) and re-applied with
  `os.chmod` on extract. Directory entries carry a trailing `/` and the MS-DOS
  directory attribute bit.
- **mtime:** **not** preserved. Entries carry a fixed 1980-01-01 MS-DOS
  timestamp. DOS time has only 2-second resolution and no timezone; faithful
  mtime round-tripping is out of scope for v1 (documented in
  PYTHON_DIFFERENCES).
- **zip64:** **deferred.** Entries/offsets > 4 GiB or > 65535 members raise a
  catchable `BadZipFile` rather than writing an invalid archive.
- **Security (mandatory):** `extract` / `extractall` reject member names that
  escape the destination (absolute, drive-letter, `..` traversal); all members
  are validated up front (fail-closed). (ZIP has no symlink entry type in the v1
  writer.)
- **Surface:** `zipfile.open(name, mode="r", compression=STORED) -> ZipFile`,
  `ZipInfo`, `write(filename, arcname="")`, `writestr(arcname, str)` (UTF-8),
  `writebytes(arcname, bytes)`, `namelist` / `infolist` / `getinfo`, `read`
  (CRC-checked), `extract` / `extractall`, and `close_`. A `with`-manager;
  `close_` spelled with the trailing underscore because `close` is a Zap keyword.

## Rationale

Pure-Zap keeps the container logic uniform with `tarfile` and off the
runtime-C merge-queue path. Reading sizes from the central directory (not the
local header) is both simpler and more robust. A fixed DOS timestamp avoids a
calendar-conversion dependency for a field ZIP represents only coarsely; the zip
acceptance tests require mode round-trip, not mtime.

## Consequences

- The shutil `zip` format (#2432) is unblocked.
- No mtime round-trip and no zip64 in v1 (both documented, both catchable where
  they would otherwise produce a wrong archive).
- `writestr` takes a `str` (UTF-8 encoded); raw bytes go through `writebytes`
  because Zap has no str/bytes overload — recorded in PYTHON_DIFFERENCES.

<!-- Related: stdlib/2439-tarfile-bundled-module.md, stdlib/2432-shutil-archive-api.md -->
