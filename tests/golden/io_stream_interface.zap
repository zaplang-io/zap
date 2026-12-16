# Golden fixture: the common stream interfaces (zaplang-io/zap#1811) and the
# typed stream objects (#1805). TextWriter / TextReader / BinaryWriter /
# BinaryReader are structural: File, fs.temp_file, io.writer, sys.stdout() /
# sys.stderr(), sys.stdin(), LineReader, StringIO, BytesIO, SpooledTemporaryFile
# and a user struct all conform. print(file=...) accepts an int fd or any
# TextWriter and goes through the writer's own write (so a buffered io.writer
# keeps its ordering) and, with flush=True, its flush.

import fs
import io
import os
import sys


# A user type is a TextWriter just by having write(str) and flush().
struct Upper:
    list[str] parts
    int64 flushes

    def write(self, str s) -> int64:
        self.parts.append(s.upper())
        return len(s)

    def flush(self):
        self.flushes = self.flushes + 1


def report(TextWriter out, str name, int64 n):
    print(name + ":", n, file=out)
    out.write("-- end of " + name + "\n")
    out.flush()


def first_line(TextReader src) -> str:
    return src.readline(-1)


def copy_bytes(BinaryReader src, BinaryWriter dst) -> int64:
    auto data = src.read_bytes(-1)
    dst.write_bytes(data)
    dst.flush()
    return len(data)


def main():
    auto d = fs.mkdtemp()
    auto p = d + "/out.txt"

    # --- print(file=...) into every writer kind ------------------------------
    auto buf = io.StringIO()
    print("to", "stringio", 1, file=buf)
    print("no newline", file=buf, end="|", sep="+", flush=True)
    print(repr(buf.getvalue()))

    with open(p, "w") as f:
        print("to file", file=f)
        print("second", 2, file=f, flush=True)
    print(repr(fs.read_file(p)))

    with fs.temp_file() as t:
        print("to temp file", file=t)
        t.seek(0)
        print(repr(t.read()))

    auto u = Upper([], 0)
    print("to a", "user type", file=u)
    print("flushed", file=u, flush=True)
    print(u.parts[0] + u.parts[1] + "flushes=" + str(u.flushes))

    # an io.writer buffers until flush / close: print(file=w) goes through it.
    int64 wfd = io.open(p, "w")
    auto w = io.writer(wfd)
    print("buffered", file=w)
    print("before flush: " + repr(fs.read_file(p)))
    print("flushing", file=w, flush=True)
    print("after flush: " + repr(fs.read_file(p)))
    w.close_()

    # sys.stdout() / sys.stderr() objects share print's stdout buffer.
    print("plain print")
    print("via sys.stdout()", file=sys.stdout())
    print("via sys.stdout() flushed", file=sys.stdout(), flush=True)
    print("via fd 1", file=1)
    print("to stderr", file=sys.stderr())

    # --- functions written against the interfaces ----------------------------
    report(sys.stdout(), "stdout", 1)
    auto sb = io.StringIO()
    report(sb, "stringio", 2)
    print(repr(sb.getvalue()))
    auto ub = Upper([], 0)
    report(ub, "user", 3)
    print(str(len(ub.parts)) + " parts, flushes=" + str(ub.flushes))
    TextWriter tw = io.StringIO()
    tw.write("through an interface value")
    print("file=interface", file=tw)

    fs.write_file(p, "first\nsecond\n")
    print(repr(first_line(open(p))))
    print(repr(first_line(io.StringIO("sio line\nnext"))))
    print(repr(first_line(fs.open_reader(p))))
    print(repr(first_line(io.lines(io.reader(io.open(p))))))
    TextReader tr = io.StringIO("a\nb\n")
    print(repr(tr.read(-1)))

    # --- binary interfaces ----------------------------------------------------
    auto bsrc = io.BytesIO(b"\x00binary\xff")
    auto bdst = io.BytesIO()
    print("copied " + str(copy_bytes(bsrc, bdst)) + " " + repr(bdst.getvalue()))
    with open(p, "wb") as fb:
        print("to file " + str(copy_bytes(io.BytesIO(b"file-bytes"), fb)))
    print(repr(fs.read_bytes(p)))
    with open(p, "rb") as rb:
        auto sp = spooled_temp_file(4)
        print("to spooled " + str(copy_bytes(rb, sp)) + " rolled=" + str(sp.rolled()))
        sp.seek(0)
        print(repr(sp.read_bytes(-1)))
    print("to stdout " + str(copy_bytes(io.BytesIO(b"raw\n"), sys.stdout())))

    # --- LineReader read / readline(size) -------------------------------------
    fs.write_file(p, "0123456789\nabc\n")
    with fs.open_reader(p) as lr:
        print(repr(lr.readline(4)))
        print(repr(lr.readline(-1)))
        print(repr(lr.read(2)))
        print(repr(lr.read(-1)))
        print(repr(lr.read(-1)))

    # File.readlines(hint) follows CPython: hint <= 0 reads all, otherwise stop
    # once the total EXCEEDS the hint (it used to stop when it reached it).
    fs.write_file(p, "l1\nl2\nlast")
    with open(p) as hf:
        print("readlines(3)=" + str(len(hf.readlines(3))))
    with open(p) as hf:
        print("readlines(0)=" + str(len(hf.readlines(0))))
    with open(p) as hf:
        print("readlines(2)=" + str(len(hf.readlines(2))))

    fs.rmtree(d)
    print("done")
