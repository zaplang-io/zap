# Stat one-syscall snapshot + new fields, lstat, fstat, and the richer DirEntry
# (zaplang-io/zap#1781). Output is environment-independent: raw ino/dev/uid/gid
# and timestamps vary per host, so the fixture prints only invariant PROPERTIES
# (a written size, a >=1 / >0 check, nanosecond-vs-second consistency, a path
# join, an error class). Symlink-specific stat/lstat divergence is covered by the
# #1780 golden (os.symlink lands there). Runs on POSIX (Linux x86_64/aarch64).
import os
import fs
import io

def main():
    str dir = fs.mkdtemp()
    str f = dir + "/data.txt"
    fs.write_file(f, "hello world")

    # One-syscall snapshot: every field comes from the same stat(2).
    Stat st = fs.stat(f)
    print(st.size)
    if st.is_file:
        print("is_file")
    if not st.is_symlink:
        print("not_symlink")
    if st.nlink >= 1:
        print("nlink_ok")
    if st.ino > 0:
        print("ino_ok")
    # Nanosecond timestamps are consistent with the whole-second field.
    if st.mtime_ns >= st.mtime * 1000000000 and st.mtime_ns < (st.mtime + 1) * 1000000000:
        print("mtime_ns_ok")
    # atime / uid / gid / dev are readable (host-specific values not printed).
    int64 probe = st.atime + st.uid + st.gid + st.dev + st.ctime_ns + st.atime_ns
    if probe == probe:
        print("fields_readable")

    # lstat on a regular file is not a symlink.
    Stat ls = fs.lstat(f)
    if not ls.is_symlink:
        print("lstat_not_symlink")

    # os.stat kwarg form resolves to the same snapshot.
    Stat os_st = os.stat(f, follow_symlinks=True)
    if os_st.size == st.size:
        print("os_stat_ok")

    # fstat of an open descriptor sees the same size.
    int64 fd = io.open(f, "r")
    Stat fst = os.fstat(fd)
    if fst.size == st.size:
        print("fstat_ok")
    io.close_fd(fd)

    # A bad fstat raises OSError.
    try:
        Stat bad = os.fstat(999999)
        print("fstat_no_raise")
    except OSError:
        print("fstat_oserror")

    # DirEntry: new path / is_symlink fields and the stat() / inode() methods.
    fs.write_file(dir + "/b.txt", "second")
    for e in fs.scandir(dir):
        print(e.name)
        if e.path == dir + "/" + e.name:
            print("path_ok")
        if not e.is_symlink:
            print("entry_not_symlink")
        Stat es = e.stat()
        if es.is_file:
            print("entry_is_file")
        if e.inode() > 0:
            print("inode_ok")
