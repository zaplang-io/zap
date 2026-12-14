# Merged golden (zaplang-io/zap#2440, #2206 Tier-3 convention): the bundled
# `zipfile` container — STORE + DEFLATE write/read round-trips, CRC-32 validation,
# Unix-mode round-trip via external_attr, and every corruption / traversal
# rejection. POSIX-only (chmod); the end-to-end suite runs on Linux + ARM. Each
# case prints only its `== case: <stem> ==` banner, so `.expected` is the sorted
# banner list.

import zipfile
import fs
import os

# Little-endian u32 read helper for the mutation cases (the module's own are
# private); EOCD is the final 22 bytes since we write no archive comment.
def _u32(bytes d, int64 o) -> int64:
    return d[o] | d[o + 1] << 8 | d[o + 2] << 16 | d[o + 3] << 24

def _cd_offset(bytes d) -> int64:
    int64 eocd = len(d) - 22
    return _u32(d, eocd + 16)

# === case: c0_corrupt ===
# A removed end-of-central-directory record, a too-short file, and a flipped
# central-directory signature all raise a catchable BadZipFile.
def c0_corrupt():
    str d = fs.mkdtemp()
    with zipfile.open(d + "/a.zip", "w") as zf:
        zf.writestr("f.txt", "hello")
    bytes whole = fs.read_bytes(d + "/a.zip")

    # Drop the 22-byte EOCD -> no end-of-central-directory record.
    fs.write_bytes(d + "/noeocd.zip", whole[:len(whole) - 22])
    assert _raises_open(d + "/noeocd.zip")

    # A file far too short to be a zip.
    fs.write_bytes(d + "/tiny.zip", whole[:8])
    assert _raises_open(d + "/tiny.zip")

    # Flip the first central-directory signature byte.
    bytearray cdbad = bytearray(whole)
    int64 cd = _cd_offset(whole)
    cdbad[cd] = cdbad[cd] ^ 0xFF
    fs.write_bytes(d + "/cdbad.zip", bytes(cdbad))
    assert _raises_open(d + "/cdbad.zip")

# === case: c1_crc ===
# Flipping a stored data byte makes the recomputed CRC-32 disagree with the
# stored value, so read() raises BadZipFile (the archive opens fine; the fault
# surfaces when the entry is decoded).
def c1_crc():
    str d = fs.mkdtemp()
    with zipfile.open(d + "/a.zip", "w") as zf:
        zf.writestr("f.txt", "AAAAAAAAAA")
    # First entry: local header is 30 bytes + 5-byte name "f.txt", so the stored
    # (uncompressed) data begins at offset 35.
    bytearray bad = bytearray(fs.read_bytes(d + "/a.zip"))
    bad[35] = bad[35] ^ 0x01
    fs.write_bytes(d + "/bad.zip", bytes(bad))
    with zipfile.open(d + "/bad.zip", "r") as zf:
        auto raised = False
        try:
            zf.read("f.txt")
        except zipfile.BadZipFile:
            raised = True
        assert raised

# === case: c2_deflate ===
# A compressible payload stored with DEFLATE actually shrinks and round-trips
# byte-for-byte; the CRC check passes on read.
def c2_deflate():
    str d = fs.mkdtemp()
    str payload = _repeat("abcd", 1000)
    with zipfile.open(d + "/a.zip", "w", compression=zipfile.DEFLATED) as zf:
        zf.writestr("big.txt", payload)
    with zipfile.open(d + "/a.zip", "r") as zf:
        auto zi = zf.getinfo("big.txt")
        assert zi.compress_type == zipfile.DEFLATED
        assert zi.compress_size < zi.file_size
        assert str(zf.read("big.txt"), "utf-8") == payload

# === case: c3_empty ===
# An archive with no members writes just an EOCD and reads back empty.
def c3_empty():
    str d = fs.mkdtemp()
    with zipfile.open(d + "/empty.zip", "w") as zf:
        pass
    with zipfile.open(d + "/empty.zip", "r") as zf:
        assert zf.namelist() == []
        assert len(zf.infolist()) == 0
        zf.extractall(d + "/dest")

# === case: c4_metadata ===
# A file's Unix permission bits round-trip through external_attr's high 16 bits.
def c4_metadata():
    str d = fs.mkdtemp()
    fs.write_file(d + "/m.txt", "meta")
    os.chmod(d + "/m.txt", 416)  # 0o640
    with zipfile.open(d + "/a.zip", "w") as zf:
        zf.write(d + "/m.txt", arcname="m.txt")
    with zipfile.open(d + "/a.zip", "r") as zf:
        auto zi = zf.getinfo("m.txt")
        assert zi.external_attr >> 16 & 511 == 416
        zf.extractall(d + "/dest")
    assert fs.stat(d + "/dest/m.txt").mode & 511 == 416

# === case: c5_nested ===
# Explicit directory entries plus nested files read back with structure intact.
def c5_nested():
    str d = fs.mkdtemp()
    with zipfile.open(d + "/a.zip", "w", compression=zipfile.DEFLATED) as zf:
        zf.writestr("pkg/", "")
        zf.writestr("pkg/a.txt", "alpha")
        zf.writestr("pkg/sub/b.txt", "beta")
    with zipfile.open(d + "/a.zip", "r") as zf:
        auto names = zf.namelist()
        assert "pkg/" in names
        assert "pkg/a.txt" in names
        assert "pkg/sub/b.txt" in names
        assert zf.getinfo("pkg/").is_dir()
        zf.extractall(d + "/dest")
    assert fs.is_dir(d + "/dest/pkg")
    assert fs.read_file(d + "/dest/pkg/a.txt") == "alpha"
    assert fs.read_file(d + "/dest/pkg/sub/b.txt") == "beta"

# === case: c6_store ===
# STORE (the default) keeps bytes verbatim; writestr and write both round-trip,
# and read() returns the exact contents.
def c6_store():
    str d = fs.mkdtemp()
    fs.write_file(d + "/disk.txt", "from-disk")
    with zipfile.open(d + "/a.zip", "w") as zf:
        zf.writestr("mem.txt", "in-memory")
        zf.write(d + "/disk.txt", arcname="disk.txt")
    with zipfile.open(d + "/a.zip", "r") as zf:
        assert zf.getinfo("mem.txt").compress_type == zipfile.STORED
        assert str(zf.read("mem.txt"), "utf-8") == "in-memory"
        assert str(zf.read("disk.txt"), "utf-8") == "from-disk"
        zf.extractall(d + "/dest")
    assert fs.read_file(d + "/dest/mem.txt") == "in-memory"
    assert fs.read_file(d + "/dest/disk.txt") == "from-disk"

# === case: c7_traversal ===
# Member names that escape the destination (`..`, absolute) are rejected on
# extract before any byte is written.
def c7_traversal():
    for evil in ["../escape.txt", "/etc/evil.txt", "a/../../escape.txt"]:
        str d = fs.mkdtemp()
        with zipfile.open(d + "/a.zip", "w") as zf:
            zf.writestr(evil, "pwned")
        with zipfile.open(d + "/a.zip", "r") as zf:
            auto raised = False
            try:
                zf.extractall(d + "/dest")
            except zipfile.BadZipFile:
                raised = True
            assert raised

# === case: c8_unknown ===
# An unsupported compression method is rejected both when opening for write with
# a bogus method and when reading an entry whose central-directory method byte
# has been corrupted to an unknown value.
def c8_unknown():
    str d = fs.mkdtemp()
    auto raised = False
    try:
        zipfile.open(d + "/a.zip", "w", compression=99)
    except zipfile.BadZipFile:
        raised = True
    assert raised

    with zipfile.open(d + "/b.zip", "w") as zf:
        zf.writestr("f.txt", "data")
    bytes whole = fs.read_bytes(d + "/b.zip")
    bytearray mut = bytearray(whole)
    int64 cd = _cd_offset(whole)
    mut[cd + 10] = 99  # central-directory compression method low byte
    mut[cd + 11] = 0
    fs.write_bytes(d + "/c.zip", bytes(mut))
    with zipfile.open(d + "/c.zip", "r") as zf:
        auto raised2 = False
        try:
            zf.read("f.txt")
        except zipfile.BadZipFile:
            raised2 = True
        assert raised2

# True if opening `path` for reading raises BadZipFile (the archive is corrupt).
def _raises_open(str path) -> bool:
    try:
        zipfile.open(path, "r")
    except zipfile.BadZipFile:
        return True
    return False

# Repeat string `s` `n` times.
def _repeat(str s, int64 n) -> str:
    str out = ""
    int64 i = 0
    while i < n:
        out = out + s
        i = i + 1
    return out

def main():
    print("== case: c0_corrupt ==")
    c0_corrupt()
    print("== case: c1_crc ==")
    c1_crc()
    print("== case: c2_deflate ==")
    c2_deflate()
    print("== case: c3_empty ==")
    c3_empty()
    print("== case: c4_metadata ==")
    c4_metadata()
    print("== case: c5_nested ==")
    c5_nested()
    print("== case: c6_store ==")
    c6_store()
    print("== case: c7_traversal ==")
    c7_traversal()
    print("== case: c8_unknown ==")
    c8_unknown()
