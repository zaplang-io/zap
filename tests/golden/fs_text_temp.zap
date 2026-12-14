# Golden fixture: fs text reads through the shared io decode path (zaplang-io/zap
# #2433 — universal newlines + encoding/errors/newline) and readable temp files
# (#2434 — TempFile read-back, fs.temporary_file, spooled_temp_file). Only fixed
# labels / lengths are printed, never the non-deterministic temp path.

import fs
import io


def main():
    auto d = fs.mkdtemp()
    auto p = d + "/t.txt"

    # #2433: universal newlines by default, newline="" disables.
    fs.write_bytes(p, b"a\r\nb\rc\n")
    print(len(fs.read_file(p)))  # 6
    print(len(fs.read_file(p, newline="")))  # 7

    # #2433: errors policy on invalid bytes.
    fs.write_bytes(p, bytes([255]))
    print(len(fs.read_file(p, errors="replace")))  # 1
    print(len(fs.read_file(p, errors="ignore")))  # 0
    auto caught = "no"
    try:
        auto _bad = fs.read_file(p)  # strict -> UnicodeDecodeError (a ValueError)
    except ValueError:
        caught = "yes"
    print(caught)  # yes

    # #2434: temp_file text read-back.
    auto t = fs.temp_file()
    t.write("hi")
    t.seek(0, 0)
    print(t.read(-1))  # hi
    t.close_()

    # #2434: temp_file binary read-back.
    auto tb = fs.temp_file(binary=True)
    tb.write_bytes(b"xyz")
    tb.seek(0, 0)
    print(len(tb.read_bytes(-1)))  # 3
    tb.close_()

    # #2434: unnamed auto-deleted temp file.
    with fs.temporary_file() as u:
        u.write_bytes(b"qq")
        u.seek(0, 0)
        print(len(u.read_bytes(-1)))  # 2

    # #2434: spooled temp file spills past max_size.
    auto s = spooled_temp_file(4)
    s.write_bytes(b"ab")
    if s.rolled():
        print("rolled:early")
    else:
        print("spooled:mem")
    s.write_bytes(b"cdef")
    if s.rolled():
        print("rolled:disk")
    s.seek(0, 0)
    print(len(s.read_bytes(-1)))  # 6
    s.close_()

    fs.rmtree(d)
