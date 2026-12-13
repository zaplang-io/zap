# fs copy / move / copytree data-safety + metadata (zaplang-io/zap#2016, #2018,
# #2021). POSIX (Linux x86_64/aarch64): uses os.chmod / os.symlink / os.link /
# os.umask, like os_perms_links_1780. Same-class cases merged into one
# compile+link+run cycle (#2206), each behind a `== case: <stem> ==` banner,
# sorted by stem, with per-case c<idx>_ symbol prefixes. Only deterministic
# labels / bools / ints / known contents are printed, never the ephemeral temp
# path; every case cleans up with rmtree. The FIFO / socket / device
# SpecialFileError rows of #2016 are not here (no mkfifo in the surface) — they
# are covered by the runtime guard; octal modes are written in decimal with the
# octal in a comment (0o755 = 493, 0o666 = 438, 0o644 = 420).
import os
import fs

# === case: copy_into_directory ===
# #2021: fs.copy into an existing directory places the file as dst/basename(src)
# and returns that path.
def c0_main():
    str d = fs.mkdtemp()
    str src = d + "/report.txt"
    fs.write_file(src, "data")
    str dstdir = d + "/backup"
    fs.makedirs(dstdir)
    str out = fs.copy(src, dstdir)
    print(os.path_basename(out))  # report.txt
    print(os.path_dirname(out) == dstdir)  # True
    print(fs.read_file(out))  # data
    fs.rmtree(d)

# === case: copy_preserves_mode ===
# #2018: fs.copy preserves the source's permission bits; fs.copyfile copies
# contents only (a new file at 0o666 reduced by the umask, here 0).
def c1_main():
    int64 old = os.umask(0)
    str d = fs.mkdtemp()
    str src = d + "/s"
    fs.write_file(src, "x")
    os.chmod(src, 493)  # 0o755
    str dst = d + "/d"
    str _o = fs.copy(src, dst)
    print(fs.stat(dst).mode & 511 == 493)  # True (0o755 preserved)
    str dst2 = d + "/d2"
    str _o2 = fs.copyfile(src, dst2)
    print(fs.stat(dst2).mode & 511 == 438)  # True (0o666, mode NOT copied)
    int64 _r = os.umask(old)
    fs.rmtree(d)

# === case: copy_same_file_error ===
# #2016: copying a file onto itself — same path, through a symlink, or through a
# hard link — raises fs.SameFileError and leaves the file intact (never a
# 0-byte truncation). The leaf is catchable as its parent OSError.
def c2_main():
    str d = fs.mkdtemp()
    str f = d + "/keep.txt"
    fs.write_file(f, "precious")
    try:
        str _o = fs.copy(f, f)
        print("no-raise")
    except fs.SameFileError:
        print("same")
    print(len(fs.read_file(f)))  # 8
    str lf = d + "/lf"
    os.symlink(f, lf)
    try:
        str _o2 = fs.copy(f, lf)
        print("no-raise")
    except fs.SameFileError:
        print("same-link")
    print(len(fs.read_file(f)))  # 8
    str hf = d + "/hf"
    os.link(f, hf)
    try:
        str _o3 = fs.copy(f, hf)
        print("no-raise")
    except fs.SameFileError:
        print("same-hard")
    print(len(fs.read_file(f)))  # 8
    try:
        str _o4 = fs.copy(f, f)
        print("no-raise")
    except OSError:
        print("same-as-oserror")
    fs.rmtree(d)

# === case: copytree_create_parents ===
# #2021: copytree creates missing parents of the destination and returns it.
def c3_main():
    str d = fs.mkdtemp()
    str src = d + "/src"
    fs.makedirs(src)
    fs.write_file(src + "/a.txt", "A")
    str dst = d + "/x/y/z"
    str out = fs.copytree(src, dst)
    print(out == dst)  # True
    print(fs.exists(dst + "/a.txt"))  # True
    fs.rmtree(d)

# === case: copytree_dirs_exist_ok ===
# #2021: an existing destination raises FileExistsError unless dirs_exist_ok.
def c4_main():
    str d = fs.mkdtemp()
    str src = d + "/src"
    fs.makedirs(src)
    fs.write_file(src + "/a.txt", "A")
    str dst = d + "/dst"
    str _o1 = fs.copytree(src, dst)
    try:
        str _o2 = fs.copytree(src, dst)
        print("no-raise")
    except FileExistsError:
        print("exists")
    str _o3 = fs.copytree(src, dst, dirs_exist_ok=True)
    print(fs.exists(dst + "/a.txt"))  # True
    fs.rmtree(d)

# === case: copytree_nested_destination ===
# #2016: copying a tree into a sub-path of itself does NOT recurse into its own
# output — the destination directory is excluded from the walk.
def c5_main():
    str d = fs.mkdtemp()
    str src = d + "/tree"
    fs.makedirs(src)
    fs.write_file(src + "/a.txt", "A")
    fs.write_file(src + "/b.txt", "B")
    str dst = src + "/copy"
    str _o = fs.copytree(src, dst)
    print(len(fs.scandir(dst)))  # 2 (a.txt, b.txt; the output dir is skipped)
    fs.rmtree(d)

# === case: copytree_rejects_file_source ===
# #2021: a regular-file source raises NotADirectoryError and creates nothing.
def c6_main():
    str d = fs.mkdtemp()
    str f = d + "/f.txt"
    fs.write_file(f, "x")
    try:
        str _o = fs.copytree(f, d + "/g")
        print("no-raise")
    except NotADirectoryError:
        print("notadir")
    print(fs.exists(d + "/g"))  # False
    fs.rmtree(d)

# === case: copytree_self ===
# #2016: copytree onto itself raises FileExistsError and leaves files intact
# (never a tree-wide 0-byte truncation).
def c7_main():
    str d = fs.mkdtemp()
    str src = d + "/tree"
    fs.makedirs(src)
    fs.write_file(src + "/a.txt", "A")
    try:
        str _o = fs.copytree(src, src)
        print("no-raise")
    except FileExistsError:
        print("exists")
    print(fs.read_file(src + "/a.txt"))  # A
    fs.rmtree(d)

# === case: copytree_symlinks_flag ===
# #2021/#2018: by default a symlink entry is copied as its target's content;
# with symlinks=True it is recreated as a symlink.
def c8_main():
    str d = fs.mkdtemp()
    str src = d + "/src"
    fs.makedirs(src)
    fs.write_file(src + "/real.txt", "R")
    os.symlink("real.txt", src + "/lnk")
    str dst1 = d + "/d1"
    str _o1 = fs.copytree(src, dst1)
    print(fs.lstat(dst1 + "/lnk").is_symlink)  # False (copied as a regular file)
    print(fs.read_file(dst1 + "/lnk"))  # R
    str dst2 = d + "/d2"
    str _o2 = fs.copytree(src, dst2, symlinks=True)
    print(fs.lstat(dst2 + "/lnk").is_symlink)  # True (recreated as a symlink)
    fs.rmtree(d)

# === case: move_into_directory ===
# #2021: fs.move into an existing directory places the file as dst/basename(src)
# and returns that path; the source is gone.
def c9_main():
    str d = fs.mkdtemp()
    str f = d + "/f.txt"
    fs.write_file(f, "m")
    str dstdir = d + "/dd"
    fs.makedirs(dstdir)
    str out = fs.move(f, dstdir)
    print(os.path_basename(out))  # f.txt
    print(fs.exists(f))  # False
    print(fs.read_file(dstdir + "/f.txt"))  # m
    fs.rmtree(d)

# === case: write_atomic_preserves_mode ===
# #2018: write_atomic keeps an existing target's mode (not the temp's 0o600); a
# new target gets 0o666 reduced by the umask (here 0).
def c10_main():
    int64 old = os.umask(0)
    str d = fs.mkdtemp()
    str conf = d + "/conf"
    fs.write_file(conf, "a")
    os.chmod(conf, 420)  # 0o644
    fs.write_atomic(conf, "b")
    print(fs.stat(conf).mode & 511 == 420)  # True (0o644 preserved, not 0o600)
    print(fs.read_file(conf))  # b
    str fresh = d + "/fresh"
    fs.write_atomic(fresh, "c")
    print(fs.stat(fresh).mode & 511 == 438)  # True (0o666)
    int64 _r = os.umask(old)
    fs.rmtree(d)

# === case: write_atomic_through_symlink ===
# #2018: write_atomic through a symlink updates the link's target and preserves
# the link (it is not replaced by a regular file).
def c11_main():
    str d = fs.mkdtemp()
    str target = d + "/target"
    fs.write_file(target, "old")
    str link = d + "/link"
    os.symlink(target, link)
    fs.write_atomic(link, "new")
    print(fs.lstat(link).is_symlink)  # True (link preserved)
    print(fs.read_file(target))  # new
    fs.rmtree(d)

def main():
    print("== case: copy_into_directory ==")
    c0_main()
    print("== case: copy_preserves_mode ==")
    c1_main()
    print("== case: copy_same_file_error ==")
    c2_main()
    print("== case: copytree_create_parents ==")
    c3_main()
    print("== case: copytree_dirs_exist_ok ==")
    c4_main()
    print("== case: copytree_nested_destination ==")
    c5_main()
    print("== case: copytree_rejects_file_source ==")
    c6_main()
    print("== case: copytree_self ==")
    c7_main()
    print("== case: copytree_symlinks_flag ==")
    c8_main()
    print("== case: move_into_directory ==")
    c9_main()
    print("== case: write_atomic_preserves_mode ==")
    c10_main()
    print("== case: write_atomic_through_symlink ==")
    c11_main()
