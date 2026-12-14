# Golden fixture: the io file-object model (zaplang-io/zap#1791 #1796 #1798
# #1794). `open()` returns a `File` with a text and a binary surface, universal-
# newline translation, encoding/errors handling, seek/tell, a `with` block,
# line iteration, closed-file (ValueError) and wrong-direction
# (io.UnsupportedOperation) + UnicodeDecodeError errors. Only fixed labels /
# lengths / characters are printed, never the non-deterministic temp path.

import fs
import io


def main():
    auto d = fs.mkdtemp()
    auto p = d + "/f.txt"

    # Text write returns a CHARACTER count (é is one character), not bytes.
    with open(p, "w") as f:
        print(f.write("héllo\n"))  # 6

    # read(1) returns whole characters; read(-1) the rest.
    with open(p) as f:
        print(f.read(1))  # h
        print(f.read(1))  # é
        print(len(f.read(-1)))  # 4  (l l o \n)

    # Universal newlines: \r\n and lone \r fold to \n by default.
    fs.write_bytes(p, b"a\r\nb\rc\n")
    with open(p) as f:
        print(len(f.read(-1)))  # 6  (a \n b \n c \n)
    with open(p, newline="") as f:
        print(len(f.read(-1)))  # 7  (no translation)

    # Line iteration over a text file.
    fs.write_file(p, "x\ny\nz\n")
    int64 n = 0
    with open(p) as f:
        for line in f:
            n = n + len(line)
    print(n)  # 6

    # Binary surface: raw bytes, counted in bytes.
    with open(p, "wb") as f:
        print(f.write_bytes(b"abc"))  # 3
    with open(p, "rb") as f:
        print(len(f.read_bytes(-1)))  # 3

    # seek / tell on a binary file.
    auto g = open(p, "rb")
    print(len(g.read_bytes(1)))  # 1
    print(g.tell())  # 1
    print(g.seek(0, 0))  # 0
    g.close_()
    if g.closed():
        print("closed:yes")

    # Any op on a closed file raises ValueError.
    try:
        auto _bad = g.read_bytes(1)
    except ValueError:
        print("closed:valueerror")

    # A text read on a binary file raises io.UnsupportedOperation.
    try:
        auto f2 = open(p, "rb")
        auto _t = f2.read(1)
    except UnsupportedOperation:
        print("wrongdir:unsupported")

    # Invalid bytes under the strict default raise UnicodeDecodeError.
    fs.write_bytes(p, bytes([255]))
    try:
        auto f3 = open(p)
        auto _u = f3.read(-1)
    except UnicodeDecodeError:
        print("decode:unicodeerror")

    # errors="replace" turns the invalid byte into one U+FFFD character.
    with open(p, errors="replace") as f4:
        print(len(f4.read(-1)))  # 1

    fs.rmtree(d)
