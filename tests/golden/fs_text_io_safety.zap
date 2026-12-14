# fs text-read validation + write byte counts (zaplang-io/zap#2033). read_file
# (and fs.lines, which reads through it) validate UTF-8 and raise ValueError on
# invalid input; write_file / write_bytes / append return the byte count. Binary
# data is read with read_bytes (unvalidated). Same-class cases merged into one
# compile+link+run cycle (#2206), each behind a `== case: <stem> ==` banner,
# sorted by stem, with per-case c<idx>_ symbol prefixes. Deterministic output
# only; every case cleans up with rmtree. Cross-platform (no symlink/chmod).
import fs

# === case: append_count ===
# write_file / append return the byte count; the content round-trips.
def c0_main():
    str d = fs.mkdtemp()
    str f = d + "/a.txt"
    int64 n = fs.write_file(f, "ab")
    int64 m = fs.append(f, "cde")
    print(n)  # 2
    print(m)  # 3
    print(fs.read_file(f))  # abcde
    fs.rmtree(d)

# === case: invalid_utf8_raises ===
# A file holding invalid UTF-8 is a ValueError on a text read (read_file and
# lines), never an invalid str; read_bytes still returns the raw bytes.
def c1_main():
    str d = fs.mkdtemp()
    str f = d + "/bad.bin"
    int64 n = fs.write_bytes(f, b"a\xff")
    print(n)  # 2
    try:
        str _s = fs.read_file(f)
        print("no-raise")
    except ValueError:
        print("read-file:valueerror")
    try:
        auto _ls = fs.lines(f)
        print("no-raise")
    except ValueError:
        print("lines:valueerror")
    print(len(fs.read_bytes(f)))  # 2
    fs.rmtree(d)

# === case: nul_bytes_valid ===
# Embedded NUL bytes are valid UTF-8 (U+0000) and are preserved on a text read.
def c2_main():
    str d = fs.mkdtemp()
    str f = d + "/nul.txt"
    int64 n = fs.write_file(f, "\0hi\0")
    print(n)  # 4
    print(len(fs.read_file(f)))  # 4
    fs.rmtree(d)

# === case: write_counts ===
# write_file returns the character count, write_bytes the byte count.
def c3_main():
    str d = fs.mkdtemp()
    int64 a = fs.write_file(d + "/f", "hello")
    int64 b = fs.write_bytes(d + "/g", b"xyz")
    print(a)  # 5
    print(b)  # 3
    fs.rmtree(d)

def main():
    print("== case: append_count ==")
    c0_main()
    print("== case: invalid_utf8_raises ==")
    c1_main()
    print("== case: nul_bytes_valid ==")
    c2_main()
    print("== case: write_counts ==")
    c3_main()
