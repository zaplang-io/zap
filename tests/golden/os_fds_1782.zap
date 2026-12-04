# os file-descriptor operations (zaplang-io/zap#1782). POSIX (Linux x86_64 /
# aarch64). Everything runs against a private temp directory and a self-made
# pipe, so the output is environment-independent and root-safe. Octal modes are
# written in decimal with the octal in a comment (0o644 = 420).
import os
import fs

def main():
    str dir = fs.mkdtemp()
    str f = dir + "/d.txt"

    # open(O_CREAT|O_WRONLY|O_TRUNC) then write; the fd is a small non-negative
    # int, write returns the byte count.
    int64 wfd = os.open(f, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 420)
    if wfd >= 0 and os.write(wfd, b"hello") == 5:
        print("open_write_ok")
    os.close(wfd)

    # open(O_RDONLY) then read back the exact bytes.
    int64 rfd = os.open(f, os.O_RDONLY)
    if os.read(rfd, 16) == b"hello":
        print("read_ok")

    # lseek rewinds; SEEK_SET returns the new absolute offset.
    if os.lseek(rfd, 0, os.SEEK_SET) == 0 and os.read(rfd, 2) == b"he":
        print("lseek_ok")
    # SEEK_END reports the size without reading.
    if os.lseek(rfd, 0, os.SEEK_END) == 5:
        print("seek_end_ok")
    os.close(rfd)

    # pwrite / pread are positioned and do not move a separate cursor.
    int64 rw = os.open(f, os.O_RDWR)
    if os.pwrite(rw, b"ABCDE", 0) == 5 and os.pread(rw, 3, 1) == b"BCD":
        print("pread_pwrite_ok")
    os.close(rw)

    # ftruncate shrinks the file; fstat reads the new size off the descriptor.
    int64 tfd = os.open(f, os.O_RDWR)
    os.ftruncate(tfd, 3)
    if os.fstat(tfd).size == 3:
        print("ftruncate_ok")
    os.close(tfd)

    # dup makes a second descriptor onto the same file; it is also non-negative
    # and distinct from the original.
    int64 dfd = os.open(f, os.O_RDONLY)
    int64 dup = os.dup(dfd)
    if dup >= 0 and dup != dfd:
        print("dup_ok")
    # dup2 forces a chosen target number.
    int64 forced = os.dup2(dfd, dup)
    if forced == dup:
        print("dup2_ok")
    os.close(dup)
    os.close(dfd)

    # a regular file is not a tty; fsync of a valid descriptor is a no-op here.
    int64 afd = os.open(f, os.O_RDWR)
    if not os.isatty(afd):
        print("isatty_false")
    os.fsync(afd)
    os.close(afd)

    # pipe: write into the write end, read it from the read end.
    auto pr, pw = os.pipe()
    if os.write(pw, b"xy") == 2 and os.read(pr, 2) == b"xy":
        print("pipe_ok")
    os.close(pw)
    os.close(pr)
