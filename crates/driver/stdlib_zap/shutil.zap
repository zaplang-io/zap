# shutil — high-level archive orchestration (zaplang-io/zap#2432, archive-formats
# epic #2442, under the fs Python-parity epic #2011).
#
# A pure-Zap bundled module (D-0081 extension) providing CPython's `shutil`
# archive surface over the bundled `tarfile` + `zipfile` modules and the existing
# `gzip` compression:
#
#     import shutil
#
#     str path = shutil.make_archive("backup", "gztar", root_dir="src")  # -> backup.tar.gz
#     shutil.unpack_archive(path, extract_dir="out")
#     print(shutil.get_archive_formats())   # [(name, description), ...]
#
# DESIGN NOTE (home of the archive API). The sketch in #2432 wrote `fs.make_archive`,
# but `fs` is a NATIVE (Rust seam) module and a native function cannot call a
# bundled pure-Zap module, while the container logic is inherently pure-Zap. Rather
# than force a runtime-C container (which the no-workarounds golden rule forbids),
# the archive functions live in a bundled `shutil` module — which is ALSO exactly
# CPython's spelling (`shutil.make_archive`). The earlier shutil-derived helpers
# (`fs.copy` / `fs.move` / `fs.rmtree` / `fs.which` / `fs.disk_usage`) stay under
# `fs` where they already shipped natively; this split is recorded in
# PYTHON_DIFFERENCES.md.
#
# Supported formats: `zip`, `tar`, `gztar`, and (since #2441) `bztar` (tar+bzip2,
# via the `bz2` module / libbz2) and `xztar` (tar+lzma, via the `lzma` module /
# liblzma). `shutil.register_archive_format` / `register_unpack_format` (custom
# registries) are out of scope for this first cut.

import fs
import os
import tarfile
import zipfile

@exception
struct ArchiveError:
    str message

# Create an archive file and return its path. `base_name` is the name of the file
# to create, minus any format-specific extension. `format` is "zip", "tar" or
# "gztar". `root_dir` is the directory to start archiving from (default the
# current directory); `base_dir` is the directory within `root_dir` to archive
# (default "."), and becomes the common prefix of every archive member.
def make_archive(
    str base_name,
    str format,
    str root_dir = "",
    str base_dir = "",
) -> str:
    str root = root_dir if root_dir != "" else "."
    str bd = base_dir if base_dir != "" else "."
    str src = os.path_normpath(os.path_join(root, bd))
    if format == "zip":
        str archive = base_name + ".zip"
        with zipfile.open(archive, "w", compression=zipfile.DEFLATED) as zf:
            _zip_add_tree(zf, root, src)
        return archive
    if format == "tar":
        str archive = base_name + ".tar"
        with tarfile.open(archive, "w") as tf:
            tf.add(src, arcname=bd)
        return archive
    if format == "gztar":
        str archive = base_name + ".tar.gz"
        with tarfile.open(archive, "w:gz") as tf:
            tf.add(src, arcname=bd)
        return archive
    if format == "bztar":
        str archive = base_name + ".tar.bz2"
        with tarfile.open(archive, "w:bz2") as tf:
            tf.add(src, arcname=bd)
        return archive
    if format == "xztar":
        str archive = base_name + ".tar.xz"
        with tarfile.open(archive, "w:xz") as tf:
            tf.add(src, arcname=bd)
        return archive
    raise ArchiveError("unknown archive format: " + format)

# Recursively add `src`'s tree to the open zip `zf`, with member names taken
# relative to `root` (so they carry the base_dir prefix). Directories are added
# as explicit entries (trailing '/'); entries are walked in sorted order.
def _zip_add_tree(zipfile.ZipFile zf, str root, str src):
    auto rel = os.path_relpath(src, root)
    auto st = fs.lstat(src)
    if st.is_dir:
        if rel != ".":
            zf.write(src, arcname=rel)
        auto entries = fs.listdir(src)
        entries.sort()
        for child in entries:
            _zip_add_tree(zf, root, os.path_join(src, child))
        return
    # Files and symlinks alike are stored by content (zip has no symlink type in
    # the v1 writer; the symlink is followed and its target bytes are stored).
    zf.write(src, arcname=rel)

# Unpack `filename` into `extract_dir` (default the current directory). `format`
# overrides extension-based detection ("zip", "tar", "gztar"). Extraction rejects
# traversal/symlink escape (enforced by the container modules).
def unpack_archive(str filename, str extract_dir = "", str format = ""):
    str dest = extract_dir if extract_dir != "" else "."
    str fmt = format if format != "" else _detect_format(filename)
    if fmt == "zip":
        with zipfile.open(filename, "r") as zf:
            zf.extractall(dest)
        return
    if fmt == "tar":
        with tarfile.open(filename, "r") as tf:
            tf.extractall(dest)
        return
    if fmt == "gztar":
        with tarfile.open(filename, "r:gz") as tf:
            tf.extractall(dest)
        return
    if fmt == "bztar":
        with tarfile.open(filename, "r:bz2") as tf:
            tf.extractall(dest)
        return
    if fmt == "xztar":
        with tarfile.open(filename, "r:xz") as tf:
            tf.extractall(dest)
        return
    raise ArchiveError("unknown archive format: " + fmt)

# Detect an archive format from `filename`'s extension.
def _detect_format(str filename) -> str:
    if filename.endswith(".zip"):
        return "zip"
    if filename.endswith(".tar.gz") or filename.endswith(".tgz"):
        return "gztar"
    if filename.endswith(".tar.bz2") or filename.endswith(".tbz2"):
        return "bztar"
    if filename.endswith(".tar.xz") or filename.endswith(".txz"):
        return "xztar"
    if filename.endswith(".tar"):
        return "tar"
    raise ArchiveError("cannot determine archive format from filename: " + filename)

# The archive formats `make_archive` can create, each as a (name, description)
# pair, including bztar/xztar (#2441).
def get_archive_formats() -> list[(str, str)]:
    return [
        ("bztar", "bzip2'ed tar-file"),
        ("gztar", "gzip'ed tar-file"),
        ("tar", "uncompressed tar file"),
        ("xztar", "xz'ed tar-file"),
        ("zip", "ZIP file"),
    ]

# The archive formats `unpack_archive` can read, each as a (name, description)
# pair. (CPython also reports each format's extension list; Zap v1 reports the
# name/description pair — see PYTHON_DIFFERENCES.) Includes bztar/xztar (#2441).
def get_unpack_formats() -> list[(str, str)]:
    return [
        ("bztar", "bzip2'ed tar-file"),
        ("gztar", "gzip'ed tar-file"),
        ("tar", "uncompressed tar file"),
        ("xztar", "xz'ed tar-file"),
        ("zip", "ZIP file"),
    ]
