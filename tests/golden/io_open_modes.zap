# Golden fixture: open() and io.open() modes and keywords
# (zaplang-io/zap#1793). Exclusive creation ('x'), the 'b' / 't' suffixes in
# every legal order, CPython's mode validation (exactly one of r/w/a/x, at most
# one '+', not both 'b' and 't', no repeats), the full positional-or-keyword
# signature open(file, mode, buffering, encoding, errors, newline, closefd),
# the integer `file` form with closefd, and io.open's default mode.

import fs
import io
import os


def try_mode(str p, str mode):
    try:
        auto f = open(p, mode)
        f.close_()
        print(mode + ": ok")
    except FileExistsError:
        print(mode + ": FileExistsError")
    except ValueError as e:
        print(mode + ": ValueError: " + str(e))


def try_io_mode(str p, str mode):
    try:
        int64 fd = io.open(p, mode)
        io.close_fd(fd)
        print("io " + mode + ": ok")
    except FileExistsError:
        print("io " + mode + ": FileExistsError")
    except ValueError as e:
        print("io " + mode + ": ValueError: " + str(e))


def main():
    auto d = fs.mkdtemp()
    auto p = d + "/m.txt"
    auto q = d + "/new.txt"

    # --- 'x': exclusive creation ----------------------------------------------
    with open(q, "x") as f:
        f.write("created")
    print("x created: " + fs.read_file(q))
    try:
        auto _again = open(q, "x")
    except FileExistsError:
        print("x on existing: FileExistsError")
    except OSError:
        print("x on existing: wrong OSError")
    os.remove(q)
    with open(q, "x+") as f:
        f.write("rw")
        f.seek(0)
        print("x+ read back: " + f.read())
        print("x+ readable=" + str(f.readable()) + " writable=" + str(f.writable()))
    os.remove(q)
    with open(q, "xb") as f:
        f.write_bytes(b"\x00\x01")
    print("xb size=" + str(fs.size(q)))

    # --- every legal spelling ---------------------------------------------------
    fs.write_file(p, "seed")
    for mode in ["r", "rt", "tr", "rb", "br", "r+", "+r", "r+b", "rb+", "b+r", "r+t", "rt+"]:
        try_mode(p, mode)
    for mode in ["w", "wt", "wb", "w+", "w+b", "wb+", "a", "ab", "a+", "a+b", "at+"]:
        try_mode(p, mode)
    os.remove(q)
    for mode in ["x", "xt", "xb", "x+", "xb+"]:
        try_mode(q, mode)
        os.remove(q)

    # --- illegal combinations -------------------------------------------------
    for mode in ["", "rw", "ra", "wx", "rr", "r++", "bb", "rbb", "rbt", "tb", "b", "+", "U", "rU", "r ", "q", "R"]:
        try_mode(p, mode)

    # --- io.open: default mode and the same mode grammar ------------------------
    fs.write_file(p, "io-data")
    int64 fd = io.open(p)
    print("io.open default: " + io.read(fd, 7))
    io.close_fd(fd)
    int64 kfd = io.open(path=p)
    print("io.open keyword path: " + io.read(kfd, 2))
    io.close_fd(kfd)
    for mode in ["r", "rb", "rt", "r+b", "w", "wb", "a", "ab+"]:
        try_io_mode(p, mode)
    try_io_mode(q, "x")
    try_io_mode(q, "x")
    try_io_mode(q, "xb")
    for mode in ["rw", "bt", "", "z"]:
        try_io_mode(p, mode)

    # --- keywords and positional order ---------------------------------------
    fs.write_file(p, "kw")
    with open(p, mode="r") as f:
        print("mode=: " + f.read())
    with open(file=p, mode="rb") as f:
        print("file=: " + str(len(f.read_bytes())))
    with open(path=p) as f:
        print("path=: " + f.read())
    with open(p, "r", -1, "utf-8") as f:
        print("positional encoding: " + f.read())
    with open(p, "r", -1, "utf-8", "strict", None) as f:
        print("positional newline: " + f.read())
    with open(p, encoding="utf-8") as f:
        print("encoding=: " + f.read())
    with open(p, encoding=None, errors=None, newline=None) as f:
        print("None defaults: " + f.read())
    with open(p, "r", buffering=1) as f:
        print("line buffering: " + f.read())
    with open(p, "r", buffering=4096) as f:
        print("sized buffering: " + f.read())
    with open(p, "rb", buffering=0) as f:
        print("unbuffered binary: " + str(len(f.read_bytes())))
    with open(p, "w", buffering=1) as f:
        f.write("lb")
    print("after buffered write: " + fs.read_file(p))
    try:
        auto _u = open(p, "r", buffering=0)
    except ValueError as e:
        print("unbuffered text: " + str(e))
    try:
        auto _c = open(p, closefd=False)
    except ValueError as e:
        print("closefd with name: " + str(e))

    # --- an int `file` wraps an open descriptor ---------------------------------
    fs.write_file(p, "descriptor")
    int64 raw = os.open(p, os.O_RDONLY)
    with open(raw, closefd=False) as f:
        print("fd read: " + f.read())
        print("fd name is the number: " + str(f.name == str(raw)))
    # closefd=False: the descriptor is still open after the with block.
    os.lseek(raw, 0, os.SEEK_SET)
    print("still open: " + str(os.read(raw, 4)))
    with open(raw, "r") as f:
        print("owned fd read: " + f.read(4))
    try:
        os.fstat(raw)
        print("owned fd: still open")
    except OSError:
        print("owned fd: closed by close_")
    try:
        auto _n = open(-1)
    except ValueError as e:
        print("negative fd: " + str(e))
    try:
        auto _b = open(987654)
    except OSError:
        print("bad fd: OSError")

    fs.rmtree(d)
    print("done")
