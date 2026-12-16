# Golden fixture: io.StringIO (zaplang-io/zap#1809), mirroring CPython's
# io.StringIO: character positions, every newline mode, overwrite in the
# middle, seek past the end, truncate (never extends), readline / readlines /
# iteration, `with`, print(file=buf), and ValueError after close_(). The
# expected output is CPython 3.13's for the same operations.

import io


def show(str label, str value):
    print(label + "=" + repr(value))


def lines_of(StringIO s) -> str:
    auto out = ""
    for line in s:
        out = out + repr(line)
    return out


def main():
    # --- the example from the issue -----------------------------------------
    auto buf = io.StringIO()
    buf.write("a,b\n")
    buf.write("1,2\n")
    print(buf.getvalue(), end="")
    buf.seek(0)
    for line in buf:
        print(line, end="")

    # --- empty ------------------------------------------------------------------
    auto e = io.StringIO()
    show("empty getvalue", e.getvalue())
    show("empty read", e.read())
    show("empty readline", e.readline())
    print("empty tell=" + str(e.tell()) + " lines=" + str(len(e.readlines())))

    # --- multi-byte text: positions count characters -------------------------
    auto m = io.StringIO("héllo wörld ✓")
    show("read 2", m.read(2))
    print("tell after 2=" + str(m.tell()))
    print("seek end=" + str(m.seek(0, io.SEEK_END)))
    m.seek(6)
    show("from 6", m.read(5))
    show("read negative", m.read(-5))
    m.seek(0)
    show("read all", m.read())
    show("read at end", m.read())
    print("write returns chars=" + str(m.write("ü€")))
    show("after append", m.getvalue())

    # --- overwrite in the middle ----------------------------------------------
    auto o = io.StringIO("abcdef")
    o.seek(2)
    o.write("XY")
    show("overwrite", o.getvalue())
    print("tell after overwrite=" + str(o.tell()))
    o.write("1234")
    show("overwrite past end", o.getvalue())

    # --- seek past the end then write pads with NUL ---------------------------
    auto g = io.StringIO("ab")
    print("seek past end=" + str(g.seek(5)))
    g.write("Z")
    show("padded", g.getvalue())
    print("padded length=" + str(len(g.getvalue())))

    # --- truncate never extends and keeps the position --------------------------
    auto t = io.StringIO("abcdef")
    t.seek(2)
    print("truncate()=" + str(t.truncate()))
    show("after truncate()", t.getvalue())
    print("tell after truncate=" + str(t.tell()))
    print("truncate(10)=" + str(t.truncate(10)))
    show("not extended", t.getvalue())
    print("truncate(1)=" + str(t.truncate(1)))
    show("shorter", t.getvalue())
    print("truncate(None)=" + str(t.truncate(None)))
    try:
        t.truncate(-1)
    except ValueError as err:
        print("truncate(-1): ValueError: " + str(err))

    # --- seek errors ------------------------------------------------------------
    auto s = io.StringIO("abc")
    try:
        s.seek(-1)
    except ValueError as err:
        print("seek(-1): ValueError: " + str(err))
    try:
        s.seek(1, io.SEEK_CUR)
    except OSError:
        print("seek(1, CUR): OSError")
    try:
        s.seek(-1, io.SEEK_END)
    except OSError:
        print("seek(-1, END): OSError")
    try:
        s.seek(0, 3)
    except ValueError as err:
        print("seek(0, 3): ValueError: " + str(err))
    print(
        "seek(0, CUR)=" + str(s.seek(0, io.SEEK_CUR)) + " seek(0, END)=" + str(s.seek(0, io.SEEK_END)),
    )

    # --- readline / readlines ---------------------------------------------------
    auto r = io.StringIO("l1\nl2\nlast")
    show("readline(1)", r.readline(1))
    show("rest of line", r.readline())
    show("readline", r.readline())
    show("readline at eof", r.readline())
    r.seek(0)
    auto all_lines = r.readlines()
    print("readlines count=" + str(len(all_lines)) + " last=" + repr(all_lines[2]))
    r.seek(0)
    print("readlines(hint=3) count=" + str(len(r.readlines(3))))
    r.seek(0)
    r.writelines(["A\n", "B\n"])
    show("writelines", r.getvalue())

    # --- newline modes (CPython io.StringIO) -------------------------------------
    auto src = "a\r\nb\rc\n"
    auto n_none = io.StringIO(src, newline=None)
    show("newline=None value", n_none.getvalue())
    print("newline=None lines=" + lines_of(io.StringIO(src, newline=None)))
    show("newline=empty value", io.StringIO(src, newline="").getvalue())
    print("newline=empty lines=" + lines_of(io.StringIO(src, newline="")))
    show("newline=LF value", io.StringIO(src).getvalue())
    print("newline=LF lines=" + lines_of(io.StringIO(src)))
    show("newline=CR value", io.StringIO(src, newline="\r").getvalue())
    print("newline=CR lines=" + lines_of(io.StringIO(src, newline="\r")))
    show("newline=CRLF value", io.StringIO(src, newline="\r\n").getvalue())
    print("newline=CRLF lines=" + lines_of(io.StringIO(src, newline="\r\n")))
    auto wn = io.StringIO(newline=None)
    wn.write("x\ny\r\nz\r")
    show("write newline=None", wn.getvalue())
    print("write newline=None tell=" + str(wn.tell()))
    try:
        auto _bad = io.StringIO("", newline="x")
    except ValueError:
        print("bad newline: ValueError")

    # --- keywords --------------------------------------------------------------
    show("initial_value=", io.StringIO(initial_value="kw").getvalue())

    # --- print(file=buf) and `with` ----------------------------------------------
    with io.StringIO() as p:
        print("one", 2, 3.5, file=p)
        print("two", file=p, end="!", flush=True)
        print("x", "y", sep="-", file=p)
        show("printed", p.getvalue())
        print(
            "capabilities readable=" + str(p.readable()) + " writable=" + str(p.writable()) + " seekable=" + str(p.seekable()) + " isatty=" + str(p.isatty()),
        )
        print("closed in with=" + str(p.closed()))

    # --- closed ------------------------------------------------------------------
    auto c = io.StringIO("gone")
    c.close_()
    print("closed=" + str(c.closed()))
    c.close_()
    c.flush()
    print("flush after close: ok")
    try:
        c.read()
    except ValueError as err:
        print("read after close: ValueError: " + str(err))
    try:
        c.getvalue()
    except ValueError:
        print("getvalue after close: ValueError")
    try:
        c.write("x")
    except ValueError:
        print("write after close: ValueError")
    try:
        c.seek(0)
    except ValueError:
        print("seek after close: ValueError")
    try:
        c.tell()
    except ValueError:
        print("tell after close: ValueError")
    try:
        c.readable()
    except ValueError:
        print("readable after close: ValueError")
    try:
        with c as again:
            again.write("x")
    except ValueError:
        print("with after close: ValueError")
    try:
        for line in c:
            print(line)
    except ValueError:
        print("iterate after close: ValueError")

    # --- many writes (buffer growth) -----------------------------------------
    auto big = io.StringIO()
    for i in range(10000):
        big.write("é")
    print("big tell=" + str(big.tell()) + " len=" + str(len(big.getvalue())))
    print("done")
