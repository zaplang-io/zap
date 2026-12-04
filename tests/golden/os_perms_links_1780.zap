# os permission / ownership / link / timestamp (zaplang-io/zap#1780). POSIX
# (Linux x86_64/aarch64). Assertions are root-safe: chmod is verified by reading
# the mode back (not by probing writability, which root bypasses), and only
# invariant properties are printed. Octal modes are written in decimal with the
# octal in a comment (0o644 = 420, 0o600 = 384, 0o22 = 18).
import os
import fs

def main():
    str dir = fs.mkdtemp()
    str f = dir + "/f.txt"
    fs.write_file(f, "abcdef")

    # chmod sets the exact permission bits (independent of umask); read them
    # back through the one-syscall stat snapshot.
    os.chmod(f, 420)
    if fs.stat(f).mode & 511 == 420:
        print("chmod_ok")
    os.chmod(f, 384)
    if fs.stat(f).mode & 511 == 384:
        print("chmod2_ok")

    # access: existence + readability (true for the owner regardless of root).
    if os.access(f, os.F_OK):
        print("exists")
    if os.access(f, os.R_OK):
        print("readable")
    # A missing path is False, never an error.
    if not os.access(dir + "/nope", os.F_OK):
        print("missing_false")

    # umask round trip: setting returns the previous mask.
    int64 old = os.umask(18)
    int64 restored = os.umask(old)
    if restored == 18:
        print("umask_ok")

    # symlink / readlink and the stat-vs-lstat symlink divergence (#1781).
    str link = dir + "/link"
    os.symlink(f, link)
    if os.readlink(link) == f:
        print("readlink_ok")
    if fs.lstat(link).is_symlink:
        print("lstat_symlink")
    if not fs.stat(link).is_symlink:
        print("stat_follows")

    # hard link bumps the link count.
    str hard = dir + "/hard"
    os.link(f, hard)
    if fs.stat(hard).nlink >= 2:
        print("hardlink_ok")

    # utime: explicit whole-second times, then the "now" form.
    os.utime(f, 1000000000, 2000000000)
    if fs.stat(f).mtime == 2000000000:
        print("utime_ok")
    os.utime(f)
    print("utime_now_ok")

    # truncate sets the size.
    os.truncate(f, 3)
    if fs.stat(f).size == 3:
        print("truncate_ok")
