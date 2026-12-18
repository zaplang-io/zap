# zipfile — read and write ZIP archives (zaplang-io/zap#2440, archive-formats
# epic #2442, under the fs Python-parity epic #2011).
#
# A pure-Zap bundled module (D-0081 extension, as `serde` / `pathlib` /
# `tarfile`): `import zipfile` resolves it as a built-in, no `zap add`. It builds
# and parses the PKZIP container entirely in memory, reusing the existing
# compression surface — `zlib.compressobj(wbits=-15)` / `decompressobj(-15)` for
# raw-DEFLATE entry streams and `zlib.crc32` for the per-entry CRC-32 — and the
# corrected `fs` / `os` primitives for extraction. No new runtime C.
#
# Surface (CPython `zipfile` shaped):
#
#     import zipfile
#
#     with zipfile.open("out.zip", "w", compression=zipfile.DEFLATED) as zf:
#         zf.write("src/a.txt", arcname="a.txt")
#         zf.writestr("hello.txt", "hi")
#     with zipfile.open("out.zip", "r") as zf:
#         print(zf.namelist())
#         auto data = zf.read("a.txt")
#         zf.extractall("dest")              # traversal-escape checked
#
# Methods: STORE (`ZIP_STORED`) and DEFLATE (`ZIP_DEFLATED`). CRC-32 is validated
# on read. Unix permission bits round-trip through the high 16 bits of
# `external_attr`. zip64 (entries or offsets > 4 GiB, or > 65535 members) is
# DEFERRED — a catchable `BadZipFile` is raised past the limit. mtime is NOT
# preserved: entries carry a fixed 1980-01-01 MS-DOS timestamp (DOS time has only
# 2-second resolution and no timezone; documented in PYTHON_DIFFERENCES).

import fs
import os
import zlib

# Compression methods (CPython's `ZIP_STORED` / `ZIP_DEFLATED`).
const int64 STORED = 0
const int64 DEFLATED = 8

# 4 GiB / 65535 zip64 thresholds.
const int64 _U32_MAX = 4294967295
const int64 _U16_MAX = 65535

# Fixed MS-DOS timestamp written for every entry: 1980-01-01 00:00:00.
const int64 _DOS_DATE = 33  # (year-1980)<<9 | month<<5 | day = 0<<9 | 1<<5 | 1
const int64 _DOS_TIME = 0

@exception
struct BadZipFile:
    str message

# One archive member. Mirrors the CPython `ZipInfo` fields Zap v1 keeps. `_data`
# holds the raw (compressed) entry bytes when reading; `_offset` is the member's
# local-header offset. On write, these are populated as the entry is staged.
struct ZipInfo:
    str filename
    int64 compress_type = 0
    int64 crc = 0
    int64 compress_size = 0
    int64 file_size = 0
    int64 external_attr = 0
    int64 _offset = 0
    bytes _data = b""

    # A directory entry (its name ends with '/', CPython convention).
    def is_dir(self) -> bool:
        return self.filename.endswith("/")

# A zip archive handle. Reference struct. Built by `zipfile.open`.
struct ZipFile:
    str _path
    bool _write
    int64 _compression = 0
    bool _closed = False
    list[ZipInfo] _members = []
    bytearray _buf = bytearray()

    # --- reading -----------------------------------------------------------

    # Every member name, in archive order (CPython `namelist`).
    def namelist(self) -> list[str]:
        list[str] out = []
        for m in self._members:
            out.append(m.filename)
        return out

    # Every member's ZipInfo, in archive order (CPython `infolist`).
    def infolist(self) -> list[ZipInfo]:
        return self._members

    # The ZipInfo for `name`, or raise KeyError (CPython `getinfo`).
    def getinfo(self, str name) -> ZipInfo:
        for m in self._members:
            if m.filename == name:
                return m
        raise KeyError("There is no item named " + name + " in the archive")

    # The uncompressed contents of member `name`, with CRC-32 validation.
    def read(self, str name) -> bytes:
        auto zi = self.getinfo(name)
        bytes raw = zi._data
        bytes out = b""
        if zi.compress_type == STORED:
            out = raw
        elif zi.compress_type == DEFLATED:
            auto d = zlib.decompressobj(-15)
            out = d.decompress(raw)
        else:
            raise BadZipFile(
                "unsupported compression method " + str(zi.compress_type) + " for " + name,
            )
        if len(out) != zi.file_size:
            raise BadZipFile("uncompressed size mismatch for " + name)
        if zlib.crc32(out) != zi.crc:
            raise BadZipFile("bad CRC-32 for " + name + " (corrupt archive)")
        return out

    # --- writing -----------------------------------------------------------

    # Add a file from disk under `arcname` (default: `filename`). A directory
    # argument adds a single directory entry (non-recursive; use shutil or walk
    # for trees, matching CPython `ZipFile.write`).
    def write(self, str filename, str arcname = ""):
        self._guard_write()
        str arc = arcname if arcname != "" else filename
        auto st = fs.lstat(filename)
        if st.is_dir:
            if not arc.endswith("/"):
                arc = arc + "/"
            self._stage(arc, b"", st.mode & 4095 | 16384, True)
            return
        auto data = fs.read_bytes(filename)
        self._stage(arc, data, st.mode & 4095, False)

    # Add a member named `arcname` whose contents are the UTF-8 encoding of the
    # string `data` (CPython `writestr`; pass raw bytes via `writebytes`).
    def writestr(self, str arcname, str data):
        self._guard_write()
        self._stage(arcname, bytes(data), 420, False)

    # Add a member named `arcname` whose contents are the raw bytes `data`.
    def writebytes(self, str arcname, bytes data):
        self._guard_write()
        self._stage(arcname, data, 420, False)

    def _guard_write(self):
        if self._closed:
            raise BadZipFile("zipfile is closed")
        if not self._write:
            raise BadZipFile("cannot write to a zipfile opened for reading")

    # Stage one entry: compute CRC + (optionally) DEFLATE, append the local file
    # header + data to the buffer, and record the ZipInfo for the central
    # directory written at close.
    def _stage(self, str arcname, bytes data, int64 mode, bool is_dir):
        auto namebytes = bytes(arcname)
        int64 crc = zlib.crc32(data)
        int64 method = STORED
        bytes stored = data
        if is_dir:
            method = STORED
            stored = b""
        elif self._compression == DEFLATED and len(data) > 0:
            auto c = zlib.compressobj(wbits=-15)
            stored = c.compress(data) + c.flush()
            method = DEFLATED
        int64 offset = len(self._buf)
        if offset > _U32_MAX or len(stored) > _U32_MAX or len(data) > _U32_MAX:
            raise BadZipFile(
                "zip64 required (entry or offset exceeds 4 GiB) — not supported",
            )
        if len(self._members) >= _U16_MAX:
            raise BadZipFile("zip64 required (more than 65535 entries) — not supported")
        # Local file header (PK\x03\x04).
        self._buf.extend(bytes([80, 75, 3, 4]))
        self._buf.extend(_le16(20))  # version needed
        self._buf.extend(_le16(0))  # flags
        self._buf.extend(_le16(method))  # compression method
        self._buf.extend(_le16(_DOS_TIME))  # mod time
        self._buf.extend(_le16(_DOS_DATE))  # mod date
        self._buf.extend(_le32(crc))  # crc-32
        self._buf.extend(_le32(len(stored)))  # compressed size
        self._buf.extend(_le32(len(data)))  # uncompressed size
        self._buf.extend(_le16(len(namebytes)))  # name length
        self._buf.extend(_le16(0))  # extra length
        self._buf.extend(namebytes)
        self._buf.extend(stored)
        int64 ext = mode << 16
        if is_dir:
            ext = ext | 16  # MS-DOS directory attribute bit (0x10)
        ZipInfo zi = ZipInfo(
            filename=arcname,
            compress_type=method,
            crc=crc,
            compress_size=len(stored),
            file_size=len(data),
            external_attr=ext,
            _offset=offset,
        )
        self._members.append(zi)

    # --- lifecycle ---------------------------------------------------------

    # Finish the archive. On write, append the central directory + EOCD and write
    # the file. Idempotent. `close_()` is the older spelling from when `close`
    # was reserved; it remains an alias (#2525).
    def close(self):
        self.close_()

    def close_(self):
        if self._closed:
            return
        self._closed = True
        if not self._write:
            return
        int64 cd_offset = len(self._buf)
        for zi in self._members:
            auto namebytes = bytes(zi.filename)
            self._buf.extend(bytes([80, 75, 1, 2]))  # PK\x01\x02
            self._buf.extend(_le16(788))  # version made by (Unix<<8 | 20 = 0x0314)
            self._buf.extend(_le16(20))  # version needed
            self._buf.extend(_le16(0))  # flags
            self._buf.extend(_le16(zi.compress_type))
            self._buf.extend(_le16(_DOS_TIME))
            self._buf.extend(_le16(_DOS_DATE))
            self._buf.extend(_le32(zi.crc))
            self._buf.extend(_le32(zi.compress_size))
            self._buf.extend(_le32(zi.file_size))
            self._buf.extend(_le16(len(namebytes)))
            self._buf.extend(_le16(0))  # extra length
            self._buf.extend(_le16(0))  # comment length
            self._buf.extend(_le16(0))  # disk number start
            self._buf.extend(_le16(0))  # internal attrs
            self._buf.extend(_le32(zi.external_attr))
            self._buf.extend(_le32(zi._offset))
            self._buf.extend(namebytes)
        int64 cd_size = len(self._buf) - cd_offset
        self._buf.extend(bytes([80, 75, 5, 6]))  # EOCD PK\x05\x06
        self._buf.extend(_le16(0))  # this disk
        self._buf.extend(_le16(0))  # disk with CD
        self._buf.extend(_le16(len(self._members)))
        self._buf.extend(_le16(len(self._members)))
        self._buf.extend(_le32(cd_size))
        self._buf.extend(_le32(cd_offset))
        self._buf.extend(_le16(0))  # comment length
        fs.write_bytes(self._path, bytes(self._buf))

    def __enter__(self) -> ZipFile:
        return self

    def __exit__(self):
        self.close_()

    # --- extraction --------------------------------------------------------

    # Extract one member into `path` (default "."), traversal-checked.
    def extract(self, str name, str path = "."):
        auto zi = self.getinfo(name)
        _extract_one(path, zi, self.read(name) if not zi.is_dir() else b"")

    # Extract every member into `path` (default "."). Directories first, then
    # files. All members are validated up front (fail-closed).
    def extractall(self, str path = "."):
        for m in self._members:
            _safe_target(path, m.filename)
        for m in self._members:
            if m.is_dir():
                _extract_one(path, m, b"")
        for m in self._members:
            if not m.is_dir():
                _extract_one(path, m, self.read(m.filename))

# --- module-level helpers ---------------------------------------------------

# Two little-endian bytes of `v` (low 16 bits).
def _le16(int64 v) -> bytes:
    return bytes([v & 255, v >> 8 & 255])

# Four little-endian bytes of `v` (low 32 bits).
def _le32(int64 v) -> bytes:
    return bytes([v & 255, v >> 8 & 255, v >> 16 & 255, v >> 24 & 255])

# Read a 16-bit little-endian integer at `data[off:]`.
def _u16(bytes data, int64 off) -> int64:
    return data[off] | data[off + 1] << 8

# Read a 32-bit little-endian integer at `data[off:]`.
def _u32(bytes data, int64 off) -> int64:
    return data[off] | data[off + 1] << 8 | data[off + 2] << 16 | data[off + 3] << 24

# Extract one member `zi` with uncompressed `content` into `dest`. Directory
# metadata/mode is applied for dirs; file mode via external_attr high bits.
def _extract_one(str dest, ZipInfo zi, bytes content):
    auto target = _safe_target(dest, zi.filename)
    int64 mode = zi.external_attr >> 16 & 65535
    if zi.is_dir():
        os.makedirs(target, 511, True)
        if mode != 0:
            os.chmod(target, mode & 4095)
        return
    auto parent = os.path_dirname(target)
    if parent != "":
        os.makedirs(parent, 511, True)
    fs.write_bytes(target, content)
    if mode != 0:
        os.chmod(target, mode & 4095)

# Resolve `dest / name`, rejecting any member whose resolved location escapes
# `dest` (absolute names, drive letters, and `..` traversal). Returns the safe
# absolute target path.
def _safe_target(str dest, str name) -> str:
    if name == "" or os.path_isabs(name):
        raise BadZipFile("unsafe archive member (absolute path): " + name)
    if _has_drive(name):
        raise BadZipFile("unsafe archive member (drive-letter path): " + name)
    auto base = os.path_abspath(dest)
    auto joined = os.path_normpath(os.path_join(base, name))
    if joined != base and not joined.startswith(base + "/"):
        raise BadZipFile("unsafe archive member (path traversal): " + name)
    return joined

# A leading Windows drive letter (e.g. "C:\\..."): defence in depth on POSIX.
def _has_drive(str name) -> bool:
    if len(name) < 2:
        return False
    auto c = ord(name[0])
    auto ok = c >= 65 and c <= 90 or c >= 97 and c <= 122
    return ok and ord(name[1]) == 58

# Parse the whole archive bytes: find the EOCD, walk the central directory, and
# for each record slice out the entry's compressed bytes from its local header.
def _parse(bytes data) -> list[ZipInfo]:
    int64 total = len(data)
    int64 eocd = _find_eocd(data)
    int64 count = _u16(data, eocd + 10)
    int64 cd_off = _u32(data, eocd + 16)
    list[ZipInfo] out = []
    int64 p = cd_off
    int64 i = 0
    while i < count:
        if p + 46 > total or _u32(data, p) != 33639248:  # PK\x01\x02 == 0x02014b50
            raise BadZipFile("bad central directory record (corrupt archive)")
        int64 method = _u16(data, p + 10)
        int64 crc = _u32(data, p + 16)
        int64 csize = _u32(data, p + 20)
        int64 usize = _u32(data, p + 24)
        int64 nlen = _u16(data, p + 28)
        int64 elen = _u16(data, p + 30)
        int64 clen = _u16(data, p + 32)
        int64 ext = _u32(data, p + 38)
        int64 lho = _u32(data, p + 42)
        str name = str(data[p + 46:p + 46 + nlen], "utf-8")
        auto raw = _entry_bytes(data, lho, csize)
        ZipInfo zi = ZipInfo(
            filename=name,
            compress_type=method,
            crc=crc,
            compress_size=csize,
            file_size=usize,
            external_attr=ext,
            _offset=lho,
            _data=raw,
        )
        out.append(zi)
        p = p + 46 + nlen + elen + clen
        i = i + 1
    return out

# Slice the `csize` compressed bytes that follow the local header at `lho`.
def _entry_bytes(bytes data, int64 lho, int64 csize) -> bytes:
    if lho + 30 > len(data) or _u32(data, lho) != 67324752:  # PK\x03\x04 == 0x04034b50
        raise BadZipFile("bad local file header (corrupt archive)")
    int64 nlen = _u16(data, lho + 26)
    int64 elen = _u16(data, lho + 28)
    int64 start = lho + 30 + nlen + elen
    if start + csize > len(data):
        raise BadZipFile("truncated entry data (corrupt archive)")
    return data[start:start + csize]

# Scan backwards for the End Of Central Directory signature (PK\x05\x06). We
# write no archive comment, so the EOCD is at the tail; a scan still tolerates a
# trailing comment. Raises on a missing/corrupt EOCD.
def _find_eocd(bytes data) -> int64:
    int64 total = len(data)
    if total < 22:
        raise BadZipFile("file is not a zip archive (too short)")
    int64 i = total - 22
    while i >= 0:
        if _u32(data, i) == 101010256:  # PK\x05\x06 == 0x06054b50
            return i
        i = i - 1
    raise BadZipFile("file is not a zip archive (no end-of-central-directory record)")

# Open a zip archive. `mode` is "r" (read) or "w" (write). `compression` is
# STORED (default) or DEFLATED and applies to `w` only.
def open(str name, str mode = "r", int64 compression = 0) -> ZipFile:
    if mode == "w":
        if compression != STORED and compression != DEFLATED:
            raise BadZipFile("unsupported compression method: " + str(compression))
        return ZipFile(_path=name, _write=True, _compression=compression)
    if mode == "r":
        bytes blob = fs.read_bytes(name)
        auto members = _parse(blob)
        return ZipFile(_path=name, _write=False, _members=members)
    raise BadZipFile("unknown zipfile mode: " + mode)

# True if `data` looks like a zip archive (has a findable EOCD). CPython
# `is_zipfile`-shaped, over an in-memory image.
def is_zip_bytes(bytes data) -> bool:
    if len(data) < 22:
        return False
    int64 i = len(data) - 22
    while i >= 0:
        if _u32(data, i) == 101010256:
            return True
        i = i - 1
    return False
