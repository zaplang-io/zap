# tarfile — read and write POSIX `ustar` tar archives (zaplang-io/zap#2439,
# archive-formats epic #2442, under the fs Python-parity epic #2011).
#
# A pure-Zap bundled module (D-0081 extension, as `serde` / `pathlib`): `import
# tarfile` resolves it as a built-in, no `zap add`. It builds and parses the
# 512-byte-block `ustar` container entirely in memory, reusing the existing
# compression surface (`gzip.compress` / `gzip.decompress`, RFC 1952, #2418) for
# the `:gz` modes and the corrected `fs` / `os` primitives for extraction. No new
# runtime C — the no-workarounds rule keeps every byte in Zap.
#
# Surface (CPython `tarfile` shaped):
#
#     import tarfile
#
#     with tarfile.open("out.tar", "w") as tf:
#         tf.add("src", arcname="src")       # recursively adds a tree
#     with tarfile.open("out.tar", "r") as tf:
#         for m in tf.getmembers():
#             print(m.name, m.size)
#         tf.extractall("dest")              # traversal + symlink-escape checked
#
# Modes: "r" / "w" (plain) and "r:gz" / "w:gz" (whole-archive gzip). Entry types:
# regular file (`0`), directory (`5`), symlink (`2`). Hard links (`1`) and other
# special types are read-skipped (documented in PYTHON_DIFFERENCES). Names or link
# targets longer than 100 bytes use the GNU `L` / `K` long-name/long-link
# extension records (chosen over PAX for a simpler, byte-stable encoding; see the
# ADR and PYTHON_DIFFERENCES). The archive is built in memory and flushed on
# close(); writing streams only via close, matching the v1 in-memory model.

import fs
import os
import gzip
import bz2
import lzma

# ustar typeflag byte values (the ASCII codes of the one-character flags).
const int64 REGTYPE = 48  # '0' — regular file. A NUL (0) typeflag also means regular.
const int64 DIRTYPE = 53  # '5' — directory.
const int64 SYMTYPE = 50  # '2' — symbolic link.
const int64 LNKTYPE = 49  # '1' — hard link (read-skipped on extract in v1).
const int64 GNUTYPE_LONGNAME = 76  # 'L' — GNU long-name record precedes the real header.
const int64 GNUTYPE_LONGLINK = 75  # 'K' — GNU long-link record precedes the real header.

# The GNU long-name/long-link records carry this sentinel name.
const str _GNU_LONGLINK_NAME = "././@LongLink"

@exception
struct TarError:
    str message

# One archive member: a file, directory or symlink. Mirrors CPython's `TarInfo`
# (the fields Zap v1 preserves). `typ` is the typeflag byte (REGTYPE / DIRTYPE /
# SYMTYPE). `_data` holds the member's contents when the archive was opened for
# reading (empty for directories and symlinks); it is unused on write.
struct TarInfo:
    str name  # 0o644
    int64 size = 0
    int64 mode = 420  # REGTYPE
    int64 mtime = 0
    int64 typ = 48
    str linkname = ""
    bytes _data = b""

    def isfile(self) -> bool:
        return self.typ == REGTYPE

    def isdir(self) -> bool:
        return self.typ == DIRTYPE

    def issym(self) -> bool:
        return self.typ == SYMTYPE

    def islnk(self) -> bool:
        return self.typ == LNKTYPE

# A tar archive handle. Reference struct (its buffer and member list are mutated
# in place). Built by `tarfile.open`.
struct TarFile:
    str _path
    bool _write
    str _codec = ""  # "" = plain, "gz" = gzip, "bz2" = bzip2, "xz" = lzma/xz
    bool _closed = False
    list[TarInfo] _members = []
    bytearray _buf = bytearray()

    # --- reading -----------------------------------------------------------

    # Every member, in archive order (CPython `getmembers`).
    def getmembers(self) -> list[TarInfo]:
        return self._members

    # Every member name, in archive order (CPython `getnames`).
    def getnames(self) -> list[str]:
        list[str] out = []
        for m in self._members:
            out.append(m.name)
        return out

    # The member with name `name`, or raise KeyError (CPython `getmember`).
    def getmember(self, str name) -> TarInfo:
        for m in self._members:
            if m.name == name:
                return m
        raise KeyError("filename " + name + " not found in archive")

    # The decompressed contents of a regular-file member.
    def extractfile(self, TarInfo member) -> bytes:
        if not member.isfile():
            raise TarError("not a regular file: " + member.name)
        return member._data

    # --- writing -----------------------------------------------------------

    # Recursively add `name` (a file, directory or symlink) to the archive under
    # `arcname` (default: `name`). Directories are walked in sorted order so the
    # archive layout is deterministic. Symlinks are stored as SYMTYPE with their
    # target as linkname and are NOT followed (CPython default).
    def add(self, str name, str arcname = ""):
        if self._closed:
            raise TarError("tarfile is closed")
        if not self._write:
            raise TarError("cannot add to a tarfile opened for reading")
        str arc = arcname if arcname != "" else name
        self._add_path(name, arc)

    def _add_path(self, str path, str arc):
        auto st = fs.lstat(path)
        if st.is_symlink:
            TarInfo ti = TarInfo(
                name=arc,
                size=0,
                mode=st.mode & 4095,
                mtime=st.mtime,
                typ=SYMTYPE,
                linkname=os.readlink(path),
            )
            self._emit(ti, b"")
            return
        if st.is_dir:
            TarInfo td = TarInfo(
                name=arc,
                size=0,
                mode=st.mode & 4095,
                mtime=st.mtime,
                typ=DIRTYPE,
            )
            self._emit(td, b"")
            auto entries = fs.listdir(path)
            entries.sort()
            for child in entries:
                self._add_path(os.path_join(path, child), arc + "/" + child)
            return
        if st.is_file:
            auto data = fs.read_bytes(path)
            TarInfo tf = TarInfo(
                name=arc,
                size=len(data),
                mode=st.mode & 4095,
                mtime=st.mtime,
                typ=REGTYPE,
            )
            self._emit(tf, data)
            return
        raise TarError("unsupported file type: " + path)

    # Add a member from an explicit TarInfo plus its data (CPython `addfile`).
    # The TarInfo's `size` is set from the data length.
    def addfile(self, TarInfo member, bytes data = b""):
        if self._closed:
            raise TarError("tarfile is closed")
        if not self._write:
            raise TarError("cannot add to a tarfile opened for reading")
        member.size = len(data)
        self._emit(member, data)

    # Append one member (its header block(s) + padded data) to the buffer.
    def _emit(self, TarInfo ti, bytes data):
        auto nbytes = bytes(ti.name)
        auto lbytes = bytes(ti.linkname)
        # GNU long-link record first, then long-name, then the real header
        # (the order GNU tar writes, so a GNU reader sees the long link before
        # the header that needs it).
        if len(lbytes) > 100:
            self._emit_gnu_long(GNUTYPE_LONGLINK, lbytes)
        if len(nbytes) > 100:
            self._emit_gnu_long(GNUTYPE_LONGNAME, nbytes)
        self._buf.extend(_build_header(ti, nbytes, lbytes))
        if len(data) > 0:
            self._buf.extend(data)
            self._pad(len(data))

    # Emit a GNU long-name ('L') or long-link ('K') extension record: a header
    # whose name is "././@LongLink" and whose data is the full name/link (with a
    # trailing NUL), followed by the real header carrying a truncated field.
    def _emit_gnu_long(self, int64 typ, bytes payload):
        auto full = payload + bytes([0])
        TarInfo meta = TarInfo(
            name=_GNU_LONGLINK_NAME,
            size=len(full),
            mode=420,
            mtime=0,
            typ=typ,
        )
        self._buf.extend(_build_header(meta, bytes(_GNU_LONGLINK_NAME), b""))
        self._buf.extend(full)
        self._pad(len(full))

    # Pad the buffer with zeros up to the next 512-byte block boundary.
    def _pad(self, int64 datalen):
        int64 rem = datalen % 512
        if rem != 0:
            self._buf.extend(bytearray(512 - rem))

    # --- lifecycle ---------------------------------------------------------

    # Finish the archive. On write, append the two zero terminator blocks, gzip
    # when requested, and write the file. Idempotent. Named `close_` (not
    # `close`) because `close` is a Zap keyword — the stdlib Writer/TempFile
    # convention (documented in PYTHON_DIFFERENCES).
    def close_(self):
        if self._closed:
            return
        self._closed = True
        if self._write:
            self._buf.extend(bytearray(1024))
            bytes blob = bytes(self._buf)
            if self._codec == "gz":
                blob = gzip.compress(blob)
            elif self._codec == "bz2":
                blob = bz2.compress(blob)
            elif self._codec == "xz":
                blob = lzma.compress(blob)
            fs.write_bytes(self._path, blob)

    def __enter__(self) -> TarFile:
        return self

    def __exit__(self):
        self.close_()

    # Extract one member into `path` (default ".") with traversal + symlink
    # escape rejection, then apply its mode and mtime.
    def extract(self, TarInfo member, str path = "."):
        _extract_member(path, member)

    # Extract every member into `path` (default "."). Directories first, then
    # files and symlinks, then directory mode/mtime applied in reverse so a
    # child write does not bump a parent's mtime (CPython behaviour).
    def extractall(self, str path = "."):
        # Validate every member up front so a malicious entry aborts the whole
        # extraction before any byte is written (fail-closed).
        for m in self._members:
            _safe_target(path, m.name)
            if m.issym():
                _check_symlink_target(path, m.name, m.linkname)
        for m in self._members:
            if m.isdir():
                _extract_member(path, m)
        for m in self._members:
            if not m.isdir():
                _extract_member(path, m)
        # Re-apply directory metadata last, deepest first.
        list[TarInfo] dirs = []
        for m in self._members:
            if m.isdir():
                dirs.append(m)
        int64 i = len(dirs) - 1
        while i >= 0:
            auto d = dirs[i]
            auto dst = _safe_target(path, d.name)
            os.chmod(dst, d.mode)
            os.utime(dst, d.mtime, d.mtime)
            i = i - 1

# --- module-level helpers ---------------------------------------------------

# Build one 512-byte ustar header for `ti`. `nbytes` / `lbytes` are the UTF-8
# encodings of the name / linkname (so callers that already have them for the
# >100-byte check reuse them). Fields longer than their slot are truncated here;
# the GNU long-name/long-link records carry the full value.
def _build_header(TarInfo ti, bytes nbytes, bytes lbytes) -> bytes:
    bytearray h = bytearray(512)
    _poke(h, 0, _trunc(nbytes, 100))  # name[100]
    _poke(h, 100, _octal(ti.mode & 4095, 8))  # mode[8]
    _poke(h, 108, _octal(0, 8))  # uid[8]
    _poke(h, 116, _octal(0, 8))  # gid[8]
    _poke(h, 124, _octal(ti.size, 12))  # size[12]
    _poke(h, 136, _octal(ti.mtime, 12))  # mtime[12]
    # chksum[8] left as spaces for the sum, filled in below.
    _poke(h, 148, bytes([32, 32, 32, 32, 32, 32, 32, 32]))
    h[156] = ti.typ  # typeflag[1]
    _poke(h, 157, _trunc(lbytes, 100))  # linkname[100]
    _poke(h, 257, bytes([117, 115, 116, 97, 114, 0]))  # magic "ustar\0"
    _poke(h, 263, bytes([48, 48]))  # version "00"
    # uname/gname/devmajor/devminor/prefix left zero.
    # Checksum = unsigned sum of all 512 header bytes with chksum as spaces.
    int64 sum = 0
    int64 i = 0
    while i < 512:
        sum = sum + h[i]
        i = i + 1
    auto cks = _octal6(sum)
    _poke(h, 148, cks)  # 6 octal digits
    h[154] = 0  # NUL
    h[155] = 32  # space
    return bytes(h)

# Copy `chunk` into `ba` starting at `off` (byte by byte; no slice assignment).
def _poke(bytearray ba, int64 off, bytes chunk):
    int64 i = 0
    while i < len(chunk):
        ba[off + i] = chunk[i]
        i = i + 1

# `data` truncated to at most `width` bytes.
def _trunc(bytes data, int64 width) -> bytes:
    if len(data) > width:
        return data[:width]
    return data

# A `width`-byte ustar numeric field: `width - 1` zero-padded octal digits then a
# trailing NUL (the GNU/ustar form every common reader accepts).
def _octal(int64 value, int64 width) -> bytes:
    int64 digits = width - 1
    bytearray out = bytearray(width)
    int64 v = value
    int64 i = digits - 1
    while i >= 0:
        out[i] = 48 + v % 8
        v = v // 8
        i = i - 1
    out[width - 1] = 0
    return bytes(out)

# Six zero-padded octal digits of `value` (the checksum field body).
def _octal6(int64 value) -> bytes:
    bytearray out = bytearray(6)
    int64 v = value
    int64 i = 5
    while i >= 0:
        out[i] = 48 + v % 8
        v = v // 8
        i = i - 1
    return bytes(out)

# Parse the octal integer in `data[off:off+width]`: skip leading spaces/NULs,
# read octal digits, stop at the first space or NUL.
def _parse_octal(bytes data, int64 off, int64 width) -> int64:
    int64 i = off
    int64 end = off + width
    # Skip leading spaces (32) and NULs (0).
    while i < end and (data[i] == 32 or data[i] == 0):
        i = i + 1
    int64 val = 0
    while i < end:
        auto c = data[i]
        if c < 48 or c > 55:
            break
        val = val * 8 + (c - 48)
        i = i + 1
    return val

# Decode a NUL-terminated field `data[off:off+width]` as a UTF-8 string.
def _field_str(bytes data, int64 off, int64 width) -> str:
    int64 i = off
    int64 end = off + width
    while i < end and data[i] != 0:
        i = i + 1
    return str(data[off:i], "utf-8")

# True if every byte of `data[off:off+512]` is zero (an archive terminator block).
def _is_zero_block(bytes data, int64 off) -> bool:
    int64 i = off
    int64 end = off + 512
    while i < end:
        if data[i] != 0:
            return False
        i = i + 1
    return True

# The header checksum stored in `data[off:off+512]` matches a recomputed sum
# (chksum field treated as spaces). Guards against corruption.
def _checksum_ok(bytes data, int64 off) -> bool:
    auto stored = _parse_octal(data, off + 148, 8)
    int64 sum = 0
    int64 i = 0
    while i < 512:
        auto p = off + i
        if i >= 148 and i < 156:
            sum = sum + 32
        else:
            sum = sum + data[p]
        i = i + 1
    return sum == stored

# Parse the whole archive bytes into a member list (eager, in-memory).
def _parse(bytes data) -> list[TarInfo]:
    list[TarInfo] out = []
    int64 off = 0
    int64 total = len(data)
    str pending_name = ""
    str pending_link = ""
    bool have_name = False
    bool have_link = False
    while off + 512 <= total:
        if _is_zero_block(data, off):
            # One zero block terminates (the second is optional padding).
            break
        if not _checksum_ok(data, off):
            raise TarError("bad tar header checksum (corrupt or truncated archive)")
        auto typ = data[off + 156]
        auto size = _parse_octal(data, off + 124, 12)
        int64 datoff = off + 512
        int64 nblocks = (size + 511) // 512
        if datoff + nblocks * 512 > total:
            raise TarError("truncated tar member data")
        if typ == GNUTYPE_LONGNAME:
            pending_name = str(_strip_trailing_nul(data[datoff:datoff + size]), "utf-8")
            have_name = True
            off = datoff + nblocks * 512
            continue
        if typ == GNUTYPE_LONGLINK:
            pending_link = str(_strip_trailing_nul(data[datoff:datoff + size]), "utf-8")
            have_link = True
            off = datoff + nblocks * 512
            continue
        str name = pending_name if have_name else _field_str(data, off, 100)
        str link = pending_link if have_link else _field_str(data, off + 157, 100)
        int64 tflag = REGTYPE if typ == 0 else typ
        bytes content = b""
        if tflag == REGTYPE:
            content = data[datoff:datoff + size]
        TarInfo ti = TarInfo(
            name=name,
            size=size,
            mode=_parse_octal(data, off + 100, 8),
            mtime=_parse_octal(data, off + 136, 12),
            typ=tflag,
            linkname=link,
            _data=content,
        )
        out.append(ti)
        pending_name = ""
        pending_link = ""
        have_name = False
        have_link = False
        off = datoff + nblocks * 512
    return out

# Drop a single trailing NUL (the GNU long record appends one).
def _strip_trailing_nul(bytes data) -> bytes:
    if len(data) > 0 and data[len(data) - 1] == 0:
        return data[:len(data) - 1]
    return data

# Resolve `dest / name`, rejecting any member whose resolved location escapes
# `dest` (absolute names, drive letters, and `..` traversal). Returns the safe
# absolute target path.
def _safe_target(str dest, str name) -> str:
    if name == "" or os.path_isabs(name):
        raise TarError("unsafe archive member (absolute path): " + name)
    if _has_drive(name):
        raise TarError("unsafe archive member (drive-letter path): " + name)
    auto base = os.path_abspath(dest)
    auto joined = os.path_normpath(os.path_join(base, name))
    if joined != base and not joined.startswith(base + "/"):
        raise TarError("unsafe archive member (path traversal): " + name)
    return joined

# A symlink whose target escapes `dest` is rejected: an absolute target, or a
# relative target that resolves (from the link's own directory) outside dest.
def _check_symlink_target(str dest, str name, str target):
    if os.path_isabs(target) or _has_drive(target):
        raise TarError("unsafe symlink target (absolute): " + name + " -> " + target)
    auto base = os.path_abspath(dest)
    auto linkpath = os.path_normpath(os.path_join(base, name))
    auto linkdir = os.path_dirname(linkpath)
    auto resolved = os.path_normpath(os.path_join(linkdir, target))
    if resolved != base and not resolved.startswith(base + "/"):
        raise TarError(
            "unsafe symlink target (escapes destination): " + name + " -> " + target,
        )

# A leading Windows drive letter (e.g. "C:\\..."): defence in depth on POSIX.
def _has_drive(str name) -> bool:
    if len(name) < 2:
        return False
    auto c = ord(name[0])
    auto ok = c >= 65 and c <= 90 or c >= 97 and c <= 122
    return ok and ord(name[1]) == 58

# Extract one member into `dest`, applying mode and mtime for files/symlinks.
# (Directory metadata is re-applied by extractall's final pass.)
def _extract_member(str dest, TarInfo member):
    auto target = _safe_target(dest, member.name)
    if member.isdir():
        os.makedirs(target, 511, True)
        return
    auto parent = os.path_dirname(target)
    if parent != "":
        os.makedirs(parent, 511, True)
    if member.issym():
        _check_symlink_target(dest, member.name, member.linkname)
        os.symlink(member.linkname, target)
        return
    if member.islnk():
        # Hard links are read-skipped in v1 (documented).
        return
    if member.isfile():
        fs.write_bytes(target, member._data)
        os.chmod(target, member.mode)
        os.utime(target, member.mtime, member.mtime)
        return

# Open a tar archive. `mode` is "r" / "w" (plain), "r:gz" / "w:gz" (gzip),
# "r:bz2" / "w:bz2" (bzip2, #2441) or "r:xz" / "w:xz" (lzma/xz, #2441).
def open(str name, str mode = "r") -> TarFile:
    bool write = False
    str codec = ""
    if mode == "r" or mode == "r:":
        write = False
    elif mode == "r:gz":
        codec = "gz"
    elif mode == "r:bz2":
        codec = "bz2"
    elif mode == "r:xz":
        codec = "xz"
    elif mode == "w" or mode == "w:":
        write = True
    elif mode == "w:gz":
        write = True
        codec = "gz"
    elif mode == "w:bz2":
        write = True
        codec = "bz2"
    elif mode == "w:xz":
        write = True
        codec = "xz"
    else:
        raise TarError("unknown tarfile mode: " + mode)
    if write:
        return TarFile(_path=name, _write=True, _codec=codec)
    bytes blob = fs.read_bytes(name)
    if codec == "gz":
        blob = gzip.decompress(blob)
    elif codec == "bz2":
        blob = bz2.decompress(blob)
    elif codec == "xz":
        blob = lzma.decompress(blob)
    auto members = _parse(blob)
    return TarFile(_path=name, _write=False, _codec=codec, _members=members)

# Parse an in-memory tar image into its members (used by shutil's gztar path and
# handy for tests). `data` is the raw (already-decompressed) tar bytes.
def members_from_bytes(bytes data) -> list[TarInfo]:
    return _parse(data)
