# Golden fixture: positioning on the io file object (zaplang-io/zap#1792).
# `File.seek` / `tell` / `truncate` / `seekable` / `readable` / `writable`, the
# `io.SEEK_SET` / `SEEK_CUR` / `SEEK_END` constants, the update modes (r+ / w+ /
# a+) that need them, and the raw-descriptor `io.seek` / `io.tell` /
# `io.truncate`. Mirrors CPython: seek after buffered reads discards the
# read-ahead, tell accounts for it, a negative absolute position or a bad whence
# is a ValueError, a pipe is not seekable (OSError), truncate keeps the position.
# Only fixed labels / sizes / contents are printed, never the temp path.

import fs
import io
import os


def show(str label, int64 value):
    print(label + "=" + str(value))


def main():
    auto d = fs.mkdtemp()
    auto p = d + "/seek.txt"

    # --- the constants ------------------------------------------------------
    show("SEEK_SET", io.SEEK_SET)
    show("SEEK_CUR", io.SEEK_CUR)
    show("SEEK_END", io.SEEK_END)
    show("DEFAULT_BUFFER_SIZE", io.DEFAULT_BUFFER_SIZE)
    if io.SEEK_SET == os.SEEK_SET and io.SEEK_CUR == os.SEEK_CUR and io.SEEK_END == os.SEEK_END:
        print("seek constants agree with os")

    # --- w+: write, then read back through the SAME handle -------------------
    with open(p, "w+") as f:
        f.write("hello world")
        show("tell after write", f.tell())
        show("seek set 0", f.seek(0))
        print("read back: " + f.read())
        show("seek set 6", f.seek(6, io.SEEK_SET))
        print("from 6: " + f.read(5))
        show("seek cur -5", f.seek(-5, io.SEEK_CUR))
        print("cur back: " + f.read(2))
        show("seek end 0", f.seek(0, io.SEEK_END))
        show("seek end -3", f.seek(-3, io.SEEK_END))
        print("end tail: " + f.read())
        # tell accounts for buffered read-ahead: one char read of many.
        f.seek(0)
        auto first = f.read(1)
        show("tell after 1 char", f.tell())
        print("first: " + first)
        # seek relative to the LOGICAL position, not the buffer end.
        f.seek(2, io.SEEK_CUR)
        print("after cur+2: " + f.read(1))

    # --- r+: overwrite in the middle ---------------------------------------
    fs.write_file(p, "abcdef")
    with open(p, "r+") as f:
        f.seek(2)
        f.write("XY")
        show("tell after mid write", f.tell())
        f.seek(0)
        print("r+ result: " + f.read())

    # --- seek past the end, write: a zero-filled gap -------------------------
    fs.write_file(p, "ab")
    with open(p, "rb+") as f:
        show("seek past end", f.seek(5))
        f.write_bytes(b"Z")
    auto gap = fs.read_bytes(p)
    show("gap length", len(gap))
    show("gap byte 2", gap[2])
    show("gap byte 5", gap[5])

    # --- truncate --------------------------------------------------------------
    fs.write_file(p, "0123456789")
    with open(p, "r+") as f:
        show("truncate shorter", f.truncate(4))
        show("position unchanged", f.tell())
        show("size after shorter", fs.size(p))
        show("truncate longer", f.truncate(8))
        show("size after longer", fs.size(p))
        f.seek(2)
        auto _two = f.read(1)
        show("truncate at position", f.truncate())
        show("tell after truncate()", f.tell())
        show("size after truncate()", fs.size(p))
        show("truncate None", f.truncate(None))
        try:
            f.truncate(-1)
        except OSError:
            print("truncate negative: OSError")
    print("contents: " + fs.read_file(p))

    # truncate needs a writable file.
    with open(p, "r") as f:
        try:
            f.truncate(0)
        except UnsupportedOperation:
            print("truncate read-only: UnsupportedOperation")

    # binary truncate + tell
    with open(p, "wb+") as f:
        f.write_bytes(b"abcdef")
        show("binary truncate", f.truncate(3))
        show("binary tell", f.tell())
        f.seek(0)
        show("binary read len", len(f.read_bytes()))

    # --- errors ---------------------------------------------------------------
    with open(p, "r") as f:
        try:
            f.seek(-1)
        except ValueError as e:
            print("negative seek: " + str(e))
        try:
            f.seek(0, 3)
        except ValueError as e:
            print("bad whence: " + str(e))
        try:
            f.seek(0, -1)
        except ValueError:
            print("negative whence: ValueError")
        try:
            f.seek(-100, io.SEEK_CUR)
        except OSError:
            print("before start: OSError")

    # --- capability queries -------------------------------------------------
    with open(p, "r") as f:
        print(
            "r: seekable=" + str(f.seekable()) + " readable=" + str(f.readable()) + " writable=" + str(f.writable()),
        )
    with open(p, "w") as f:
        print(
            "w: seekable=" + str(f.seekable()) + " readable=" + str(f.readable()) + " writable=" + str(f.writable()),
        )
    with open(p, "a+") as f:
        print(
            "a+: seekable=" + str(f.seekable()) + " readable=" + str(f.readable()) + " writable=" + str(f.writable()),
        )
    with open(p, "rb+") as f:
        print(
            "rb+: seekable=" + str(f.seekable()) + " readable=" + str(f.readable()) + " writable=" + str(f.writable()),
        )
    auto closed = open(p)
    closed.close_()
    try:
        closed.seekable()
    except ValueError:
        print("seekable on closed: ValueError")
    try:
        closed.readable()
    except ValueError:
        print("readable on closed: ValueError")
    try:
        closed.writable()
    except ValueError:
        print("writable on closed: ValueError")
    try:
        closed.truncate()
    except ValueError:
        print("truncate on closed: ValueError")
    try:
        closed.seek(0)
    except ValueError:
        print("seek on closed: ValueError")

    # --- append mode: writes go to the end whatever the position --------------
    fs.write_file(p, "base")
    with open(p, "a+") as f:
        show("a+ starts at end", f.tell())
        f.seek(0)
        print("a+ read: " + f.read())
        f.seek(0)
        f.write("+tail")
        f.seek(0)
        print("a+ after write: " + f.read())

    # --- a pipe is not seekable ----------------------------------------------
    auto pr, pw = os.pipe()
    auto pipe_file = open(pr, "rb")
    print("pipe seekable=" + str(pipe_file.seekable()))
    try:
        pipe_file.seek(0)
    except OSError:
        print("seek pipe: OSError")
    try:
        pipe_file.tell()
    except OSError:
        print("tell pipe: OSError")
    pipe_file.close_()
    os.close(pw)

    # --- raw descriptors: io.seek / io.tell / io.truncate ----------------------
    fs.write_file(p, "raw-data")
    int64 fd = io.open(p, "r+")
    show("io.seek end", io.seek(fd, 0, io.SEEK_END))
    show("io.tell", io.tell(fd))
    show("io.seek default whence", io.seek(fd, 4))
    print("io.read: " + io.read(fd, 4))
    show("io.truncate", io.truncate(fd, 3))
    show("raw size", fs.size(p))
    show("io.seek keyword", io.seek(fd=fd, offset=1, whence=io.SEEK_SET))
    io.close_fd(fd)
    auto qr, qw = os.pipe()
    try:
        io.seek(qr, 0)
    except OSError:
        print("io.seek pipe: OSError")
    os.close(qr)
    os.close(qw)

    # --- temp files share the surface ----------------------------------------
    with fs.temp_file() as t:
        t.write("temporary")
        show("temp seek", t.seek(0))
        show("temp truncate", t.truncate(4))
        print("temp read: " + t.read())
        print(
            "temp seekable=" + str(t.seekable()) + " readable=" + str(t.readable()) + " writable=" + str(t.writable()),
        )

    fs.rmtree(d)
    print("done")
