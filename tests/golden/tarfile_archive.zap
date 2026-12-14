# Merged golden (zaplang-io/zap#2439, #2206 Tier-3 convention): the bundled
# `tarfile` ustar container — write + read round-trips, GNU long names, symlinks,
# mode/mtime preservation, gzip (`:gz`) modes, and every corruption / traversal
# rejection. POSIX-only (symlink / chmod / utime); the golden end-to-end suite
# runs on Linux + ARM, never the Windows legs. Verification is by `assert`; each
# case prints only its `== case: <stem> ==` banner, so the `.expected` is the
# sorted banner list and a diff localizes to the exact case.

import tarfile
import fs
import os

# A directory tree written under a fresh temp dir; returns its path.
def _make_tree(str root):
    os.makedirs(root + "/pkg/sub", 511, True)
    fs.write_file(root + "/pkg/a.txt", "alpha")
    fs.write_file(root + "/pkg/sub/b.txt", "beta-content")

# === case: c0_corrupt ===
# A flipped header byte (checksum mismatch) and a truncated member both raise a
# catchable TarError rather than returning garbage or aborting.
def c0_corrupt():
    str d = fs.mkdtemp()
    fs.write_file(d + "/f.txt", "payload-bytes")
    with tarfile.open(d + "/a.tar", "w") as tf:
        tf.add(d + "/f.txt", arcname="f.txt")

    # Flip the first header byte -> stored checksum no longer matches.
    bytearray bad = bytearray(fs.read_bytes(d + "/a.tar"))
    bad[0] = bad[0] ^ 0xFF
    fs.write_bytes(d + "/bad.tar", bytes(bad))
    auto raised = False
    try:
        tarfile.open(d + "/bad.tar", "r")
    except tarfile.TarError:
        raised = True
    assert raised

    # Truncate inside the member data -> truncated-member error.
    bytes whole = fs.read_bytes(d + "/a.tar")
    fs.write_bytes(d + "/trunc.tar", whole[:600])
    auto raised2 = False
    try:
        tarfile.open(d + "/trunc.tar", "r")
    except tarfile.TarError:
        raised2 = True
    assert raised2

# === case: c1_empty ===
# An archive with nothing in it writes the two zero terminator blocks and reads
# back as an empty member list.
def c1_empty():
    str d = fs.mkdtemp()
    with tarfile.open(d + "/empty.tar", "w") as tf:
        pass
    auto raw = fs.read_bytes(d + "/empty.tar")
    assert len(raw) == 1024
    with tarfile.open(d + "/empty.tar", "r") as rf:
        assert len(rf.getmembers()) == 0
        assert rf.getnames() == []
        rf.extractall(d + "/dest")

# === case: c2_gztar ===
# The `w:gz` / `r:gz` modes route the whole archive through gzip and round-trip
# identically to the plain modes.
def c2_gztar():
    str d = fs.mkdtemp()
    _make_tree(d)
    with tarfile.open(d + "/a.tar.gz", "w:gz") as tf:
        tf.add(d + "/pkg", arcname="pkg")
    with tarfile.open(d + "/a.tar.gz", "r:gz") as rf:
        assert "pkg/a.txt" in rf.getnames()
        rf.extractall(d + "/dest")
    assert fs.read_file(d + "/dest/pkg/a.txt") == "alpha"
    assert fs.read_file(d + "/dest/pkg/sub/b.txt") == "beta-content"

# === case: c3_longname ===
# A name longer than the 100-byte ustar `name` field uses a GNU `L` long-name
# record and round-trips exactly.
def c3_longname():
    str d = fs.mkdtemp()
    os.makedirs(d + "/src", 511, True)
    str longname = "a_very_long_directory_component/another_long_component/" + _repeat("x", 90) + ".txt"
    fs.write_file(d + "/src/payload.txt", "deep-data")
    with tarfile.open(d + "/a.tar", "w") as tf:
        tf.add(d + "/src/payload.txt", arcname=longname)
    with tarfile.open(d + "/a.tar", "r") as rf:
        auto names = rf.getnames()
        assert len(names) == 1
        assert names[0] == longname
        assert len(names[0]) > 100
        rf.extractall(d + "/dest")
    assert fs.read_file(d + "/dest/" + longname) == "deep-data"

# === case: c4_metadata ===
# File mode and mtime are captured on write and re-applied on extract; directory
# mode/mtime survive too (the reverse-order metadata pass).
def c4_metadata():
    str d = fs.mkdtemp()
    os.makedirs(d + "/src/inner", 511, True)
    fs.write_file(d + "/src/inner/m.txt", "meta")
    os.chmod(d + "/src/inner/m.txt", 416)  # 0o640
    os.chmod(d + "/src/inner", 493)  # 0o755
    os.utime(d + "/src/inner/m.txt", 1700000000, 1700000000)
    os.utime(d + "/src/inner", 1700000111, 1700000111)
    with tarfile.open(d + "/a.tar", "w") as tf:
        tf.add(d + "/src/inner", arcname="inner")
    with tarfile.open(d + "/a.tar", "r") as rf:
        rf.extractall(d + "/dest")
    assert fs.stat(d + "/dest/inner/m.txt").mode & 511 == 416
    assert fs.stat(d + "/dest/inner/m.txt").mtime == 1700000000
    assert fs.stat(d + "/dest/inner").mode & 511 == 493
    assert fs.stat(d + "/dest/inner").mtime == 1700000111

# === case: c5_nested ===
# A recursively added directory tree round-trips with its full structure and
# byte-identical contents.
def c5_nested():
    str d = fs.mkdtemp()
    _make_tree(d)
    with tarfile.open(d + "/a.tar", "w") as tf:
        tf.add(d + "/pkg", arcname="pkg")
    with tarfile.open(d + "/a.tar", "r") as rf:
        auto names = rf.getnames()
        assert "pkg" in names
        assert "pkg/a.txt" in names
        assert "pkg/sub" in names
        assert "pkg/sub/b.txt" in names
        rf.extractall(d + "/dest")
    assert fs.read_file(d + "/dest/pkg/a.txt") == "alpha"
    assert fs.read_file(d + "/dest/pkg/sub/b.txt") == "beta-content"

# === case: c6_roundtrip ===
# A single regular file round-trips: name, size and contents all match, and
# extractfile returns the member bytes without touching disk.
def c6_roundtrip():
    str d = fs.mkdtemp()
    auto content = "the quick brown fox"
    fs.write_file(d + "/one.txt", content)
    with tarfile.open(d + "/a.tar", "w") as tf:
        tf.add(d + "/one.txt", arcname="one.txt")
    with tarfile.open(d + "/a.tar", "r") as rf:
        auto members = rf.getmembers()
        assert len(members) == 1
        assert members[0].name == "one.txt"
        assert members[0].size == len(bytes(content))
        assert members[0].isfile()
        assert str(rf.extractfile(members[0]), "utf-8") == content
        rf.extractall(d + "/dest")
    assert fs.read_file(d + "/dest/one.txt") == content

# === case: c7_symlink ===
# A symlink is stored as SYMTYPE with its target and recreated on extract (not
# followed on write). A symlink whose target escapes the destination is rejected.
def c7_symlink():
    str d = fs.mkdtemp()
    os.makedirs(d + "/src", 511, True)
    fs.write_file(d + "/src/real.txt", "real")
    os.symlink("real.txt", d + "/src/link.txt")
    with tarfile.open(d + "/a.tar", "w") as tf:
        tf.add(d + "/src/link.txt", arcname="link.txt")
        tf.add(d + "/src/real.txt", arcname="real.txt")
    with tarfile.open(d + "/a.tar", "r") as rf:
        auto sym = rf.getmember("link.txt")
        assert sym.issym()
        assert sym.linkname == "real.txt"
        rf.extractall(d + "/dest")
    assert os.path_islink(d + "/dest/link.txt")
    assert os.readlink(d + "/dest/link.txt") == "real.txt"

    # A symlink whose target escapes the destination is rejected on extract.
    str d2 = fs.mkdtemp()
    os.makedirs(d2 + "/src", 511, True)
    os.symlink("../../etc/passwd", d2 + "/src/evil")
    with tarfile.open(d2 + "/a.tar", "w") as tf:
        tf.add(d2 + "/src/evil", arcname="evil")
    with tarfile.open(d2 + "/a.tar", "r") as rf:
        auto raised = False
        try:
            rf.extractall(d2 + "/dest")
        except tarfile.TarError:
            raised = True
        assert raised

# === case: c8_traversal ===
# Members whose names escape the destination (`..`, absolute, drive-letter) are
# all rejected on extract before any byte is written. We hand-build the headers
# via addfile so the archive actually contains the hostile names.
def c8_traversal():
    for evil in ["../escape.txt", "/etc/evil.txt", "a/../../escape.txt"]:
        str d = fs.mkdtemp()
        with tarfile.open(d + "/a.tar", "w") as tf:
            auto ti = tarfile.TarInfo(name=evil, typ=tarfile.REGTYPE)
            tf.addfile(ti, bytes("pwned"))
        with tarfile.open(d + "/a.tar", "r") as rf:
            auto raised = False
            try:
                rf.extractall(d + "/dest")
            except tarfile.TarError:
                raised = True
            assert raised

# Repeat string `s` `n` times (no string `*` operator reliance).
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
    print("== case: c1_empty ==")
    c1_empty()
    print("== case: c2_gztar ==")
    c2_gztar()
    print("== case: c3_longname ==")
    c3_longname()
    print("== case: c4_metadata ==")
    c4_metadata()
    print("== case: c5_nested ==")
    c5_nested()
    print("== case: c6_roundtrip ==")
    c6_roundtrip()
    print("== case: c7_symlink ==")
    c7_symlink()
    print("== case: c8_traversal ==")
    c8_traversal()
