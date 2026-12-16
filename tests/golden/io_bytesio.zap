# Golden fixture: io.BytesIO (zaplang-io/zap#1809), mirroring CPython's
# io.BytesIO: byte positions, read / read1 / readline / readlines / iteration,
# overwrite in the middle, seek past the end (zero fill), clamped relative
# seeks, truncate (never extends), the read_bytes / write_bytes aliases that make
# it a BinaryReader / BinaryWriter, `with`, and ValueError after close_(). The
# expected output is CPython 3.13's for the same operations.

import io


def show(str label, bytes value):
    print(label + "=" + repr(value))


def main():
    # --- empty ------------------------------------------------------------------
    auto e = io.BytesIO()
    show("empty getvalue", e.getvalue())
    show("empty read", e.read())
    print("empty tell=" + str(e.tell()) + " lines=" + str(len(e.readlines())))

    # --- reads --------------------------------------------------------------------
    auto b = io.BytesIO(b"hello\nworld")
    show("read(2)", b.read(2))
    show("read1(2)", b.read1(2))
    show("readline()", b.readline())
    show("readline(2)", b.readline(2))
    print("tell=" + str(b.tell()))
    print("seek(-2, END)=" + str(b.seek(-2, io.SEEK_END)))
    show("read()", b.read())
    show("read at end", b.read())
    b.seek(0)
    show("read(-1)", b.read(-1))
    b.seek(0)
    show("read_bytes(3)", b.read_bytes(3))

    # --- relative seeks clamp at 0 ------------------------------------------------
    print("seek(1, CUR)=" + str(b.seek(1, io.SEEK_CUR)))
    print("seek(-100, CUR)=" + str(b.seek(-100, io.SEEK_CUR)))
    print("seek(-100, END)=" + str(b.seek(-100, io.SEEK_END)))
    try:
        b.seek(-1)
    except ValueError as err:
        print("seek(-1): ValueError: " + str(err))
    try:
        b.seek(0, 3)
    except ValueError as err:
        print("seek(0, 3): ValueError: " + str(err))

    # --- writes: overwrite, past the end, zero fill ---------------------------
    auto w = io.BytesIO(b"abcdef")
    w.seek(2)
    print("write=" + str(w.write(b"XY")))
    show("overwrite", w.getvalue())
    print("write past end=" + str(w.write_bytes(b"1234")))
    show("extended", w.getvalue())
    print("seek(20)=" + str(w.seek(20)))
    w.write(b"!")
    show("zero filled", w.getvalue())
    print("length=" + str(len(w.getvalue())))
    w.writelines([b"-a", b"-b"])
    show("writelines", w.getvalue()[20:])
    print("write empty=" + str(w.write(b"")))

    # --- truncate --------------------------------------------------------------
    auto t = io.BytesIO(b"abcdef")
    t.seek(2)
    print("truncate()=" + str(t.truncate()))
    show("after truncate()", t.getvalue())
    print("tell=" + str(t.tell()))
    print("truncate(10)=" + str(t.truncate(10)))
    show("not extended", t.getvalue())
    print("truncate(None)=" + str(t.truncate(None)))
    try:
        t.truncate(-1)
    except ValueError as err:
        print("truncate(-1): ValueError: " + str(err))

    # --- lines and iteration --------------------------------------------------
    auto l = io.BytesIO(b"l1\nl2\n\nlast")
    auto lines = l.readlines()
    print(
        "readlines count=" + str(len(lines)) + " blank=" + repr(lines[2]) + " last=" + repr(lines[3]),
    )
    l.seek(0)
    print("readlines(3) count=" + str(len(l.readlines(3))))
    l.seek(0)
    int64 n = 0
    for line in l:
        n = n + len(line)
    print("iterated bytes=" + str(n))

    # --- binary bytes round-trip ------------------------------------------------
    auto raw = io.BytesIO(bytes([0, 255, 10, 128]))
    show("raw readline", raw.readline())
    show("raw rest", raw.read())

    # --- keyword constructor + with -------------------------------------------
    with io.BytesIO(initial_bytes=b"kw") as k:
        show("initial_bytes=", k.getvalue())
        print(
            "capabilities readable=" + str(k.readable()) + " writable=" + str(k.writable()) + " seekable=" + str(k.seekable()) + " isatty=" + str(k.isatty()),
        )
        k.flush()

    # --- closed ------------------------------------------------------------------
    auto c = io.BytesIO(b"gone")
    c.close_()
    print("closed=" + str(c.closed()))
    c.close_()
    try:
        c.read()
    except ValueError as err:
        print("read after close: ValueError: " + str(err))
    try:
        c.flush()
    except ValueError:
        print("flush after close: ValueError")
    try:
        c.getvalue()
    except ValueError:
        print("getvalue after close: ValueError")
    try:
        c.write(b"x")
    except ValueError:
        print("write after close: ValueError")
    try:
        c.seek(0)
    except ValueError:
        print("seek after close: ValueError")
    try:
        with c as again:
            again.write(b"x")
    except ValueError:
        print("with after close: ValueError")

    # --- growth ----------------------------------------------------------------
    auto big = io.BytesIO()
    for i in range(20000):
        big.write(b"ab")
    print("big tell=" + str(big.tell()) + " len=" + str(len(big.getvalue())))
    print("done")
