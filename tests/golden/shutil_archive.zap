# Merged golden (zaplang-io/zap#2432, #2206 Tier-3 convention): the bundled
# `shutil` archive orchestration over `tarfile` + `zipfile` — make_archive /
# unpack_archive round-trips for every supported format (zip, tar, gztar, and the
# #2441 bztar / xztar), the format registries, traversal rejection through the
# unpack path, and the unknown-format error. POSIX-friendly; the end-to-end suite
# runs on Linux + ARM. Each case prints only its `== case: <stem> ==` banner, so
# `.expected` is the banner list. NOTE: bztar/xztar need libbz2/liblzma in the CI
# toolchain image (#2441) to link.

import shutil
import tarfile
import fs
import os

# Build a small source tree under `root/src` for archiving.
def _src_tree(str root) -> str:
    os.makedirs(root + "/src/sub", 511, True)
    fs.write_file(root + "/src/a.txt", "alpha")
    fs.write_file(root + "/src/sub/b.txt", "beta")
    return root + "/src"

# === case: c0_formats ===
# The archive / unpack format registries report every available format
# (bztar / xztar included since #2441), as (name, description).
def c0_formats():
    list[str] anames = []
    for nm, desc in shutil.get_archive_formats():
        assert desc != ""
        anames.append(nm)
    assert anames == ["bztar", "gztar", "tar", "xztar", "zip"]
    list[str] unames = []
    for nm, desc in shutil.get_unpack_formats():
        unames.append(nm)
    assert unames == ["bztar", "gztar", "tar", "xztar", "zip"]

# === case: c1_gztar ===
# gztar = tar piped through gzip; make_archive then unpack_archive round-trips.
def c1_gztar():
    str d = fs.mkdtemp()
    _src_tree(d)
    str path = shutil.make_archive(d + "/backup", "gztar", root_dir=d + "/src")
    assert path == d + "/backup.tar.gz"
    assert fs.exists(path)
    shutil.unpack_archive(path, extract_dir=d + "/out")
    assert fs.read_file(d + "/out/a.txt") == "alpha"
    assert fs.read_file(d + "/out/sub/b.txt") == "beta"

# === case: c2_tar ===
# Plain tar make_archive + unpack round-trips.
def c2_tar():
    str d = fs.mkdtemp()
    _src_tree(d)
    str path = shutil.make_archive(d + "/backup", "tar", root_dir=d + "/src")
    assert path == d + "/backup.tar"
    shutil.unpack_archive(path, extract_dir=d + "/out")
    assert fs.read_file(d + "/out/a.txt") == "alpha"
    assert fs.read_file(d + "/out/sub/b.txt") == "beta"

# === case: c3_traversal ===
# unpack_archive refuses an archive whose member escapes the destination (the
# container module's check propagates through shutil).
def c3_traversal():
    str d = fs.mkdtemp()
    with tarfile.open(d + "/evil.tar", "w") as tf:
        auto ti = tarfile.TarInfo(name="../escape.txt", typ=tarfile.REGTYPE)
        tf.addfile(ti, bytes("pwned"))
    auto raised = False
    try:
        shutil.unpack_archive(d + "/evil.tar", extract_dir=d + "/out", format="tar")
    except tarfile.TarError:
        raised = True
    assert raised

# === case: c4_unavailable ===
# An unknown format raises a catchable ArchiveError from make_archive; detection
# also fails cleanly for an unrecognized extension.
def c4_unavailable():
    str d = fs.mkdtemp()
    _src_tree(d)
    for fmt in ["7zip", "rar"]:
        auto raised = False
        try:
            shutil.make_archive(d + "/x", fmt, root_dir=d + "/src")
        except shutil.ArchiveError:
            raised = True
        assert raised
    fs.write_file(d + "/mystery.dat", "junk")
    auto det = False
    try:
        shutil.unpack_archive(d + "/mystery.dat", extract_dir=d + "/out")
    except shutil.ArchiveError:
        det = True
    assert det

# === case: c5_zip ===
# zip make_archive + unpack round-trips, deflating the tree.
def c5_zip():
    str d = fs.mkdtemp()
    _src_tree(d)
    str path = shutil.make_archive(d + "/backup", "zip", root_dir=d + "/src")
    assert path == d + "/backup.zip"
    shutil.unpack_archive(path, extract_dir=d + "/out")
    assert fs.read_file(d + "/out/a.txt") == "alpha"
    assert fs.read_file(d + "/out/sub/b.txt") == "beta"

# === case: c6_bztar ===
# bztar = tar piped through bzip2 (#2441); make_archive then unpack round-trips.
def c6_bztar():
    str d = fs.mkdtemp()
    _src_tree(d)
    str path = shutil.make_archive(d + "/backup", "bztar", root_dir=d + "/src")
    assert path == d + "/backup.tar.bz2"
    assert fs.exists(path)
    shutil.unpack_archive(path, extract_dir=d + "/out")
    assert fs.read_file(d + "/out/a.txt") == "alpha"
    assert fs.read_file(d + "/out/sub/b.txt") == "beta"

# === case: c7_xztar ===
# xztar = tar piped through lzma/xz (#2441); make_archive then unpack round-trips.
def c7_xztar():
    str d = fs.mkdtemp()
    _src_tree(d)
    str path = shutil.make_archive(d + "/backup", "xztar", root_dir=d + "/src")
    assert path == d + "/backup.tar.xz"
    assert fs.exists(path)
    shutil.unpack_archive(path, extract_dir=d + "/out")
    assert fs.read_file(d + "/out/a.txt") == "alpha"
    assert fs.read_file(d + "/out/sub/b.txt") == "beta"

def main():
    print("== case: c0_formats ==")
    c0_formats()
    print("== case: c1_gztar ==")
    c1_gztar()
    print("== case: c2_tar ==")
    c2_tar()
    print("== case: c3_traversal ==")
    c3_traversal()
    print("== case: c4_unavailable ==")
    c4_unavailable()
    print("== case: c5_zip ==")
    c5_zip()
    print("== case: c6_bztar ==")
    c6_bztar()
    print("== case: c7_xztar ==")
    c7_xztar()
