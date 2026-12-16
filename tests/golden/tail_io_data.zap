# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 18 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import os
import fs
import io
import url

# === case: base64_vectors ===
# Golden fixture: base64 encode/decode, standard and URL-safe, with and without
# padding (ticket #337). The ASCII inputs are the RFC 4648 §10 test vectors; the
# binary input [251, 255] exercises the two alphabet-specific characters.
def c0_main():
    print(base64.encode(b""))  # (empty)
    print(base64.encode(b"f"))  # Zg==
    print(base64.encode(b"fo"))  # Zm8=
    print(base64.encode(b"foo"))  # Zm9v
    print(base64.encode(b"foob"))  # Zm9vYg==
    print(base64.encode(b"fooba"))  # Zm9vYmE=
    print(base64.encode(b"foobar"))  # Zm9vYmFy
    print(base64.encode_nopad(b"f"))  # Zg
    print(base64.encode_nopad(b"fooba"))  # Zm9vYmE
    print(base64.encode(bytes([251, 255])))  # +/8=
    print(base64.urlsafe_encode(bytes([251, 255])))  # -_8=
    print(base64.urlsafe_encode_nopad(bytes([251, 255])))  # -_8
    print(str(base64.decode("Zm9vYmFy"), "utf-8"))  # foobar
    print(str(base64.decode("Zg=="), "utf-8"))  # f
    print(str(base64.decode("Zg"), "utf-8"))  # f  (missing padding tolerated)
    print(hex.encode(base64.urlsafe_decode("-_8=")))  # fbff

    assert base64.decode(" \t\r\n") == b""
    assert base64.urlsafe_decode("Zg=\r\n=") == b"f"
    assert base64.decode("Zm8=") == b"fo"
    assert base64.decode("Zm9v\nYmFy") == b"foobar"
    assert base64.urlsafe_decode("Zm9v\r\nYmFy") == b"foobar"
    for bad in ["Z", "Zm9vY", "A===", "Zg=", "=Zm9v", "Zm=9v", "Zg==!!!!", "Zg==Zm9v", "Zg===", "Zm9v=", "="]:
        try:
            auto ignored = base64.decode(bad)
            assert False
        except ValueError:
            pass
        try:
            auto ignored = base64.urlsafe_decode(bad)
            assert False
        except ValueError:
            pass

    bytes custom = base64.b64encode(altchars=b"!@", s=bytes([251, 255]))
    assert custom == b"!@8="
    assert base64.b64decode(custom, altchars=b"!@", validate=True) == bytes([251, 255])
    assert base64.b64decode(validate=True, s="Zg==") == b"f"
    assert base64.b64decode("Zm9v!\x0cYmFy") == b"foobar"
    assert base64.b64decode("=Zm=9v") == b"foo"
    assert base64.b64decode("Zg==Zm9v") == b"f"
    for bad in ["Zm9v!", "Zm9v\n", "=Zm9v", "Zm=9v", "Zg==!!!!", "Zg==Zm9v", "Zg===", "-_8="]:
        try:
            auto ignored = base64.b64decode(bad, validate=True)
            assert False
        except ValueError:
            pass
    for bad in ["Z", "Zm9vY", "A===", "Zg", "Zg=", "-_8=", "Zm9vé"]:
        try:
            auto ignored = base64.b64decode(bad)
            assert False
        except ValueError:
            pass
    for alt in [b"", b"?", b"???"]:
        try:
            auto ignored = base64.b64encode(b"", altchars=alt)
            assert False
        except ValueError:
            pass
        try:
            auto ignored = base64.b64decode("", altchars=alt)
            assert False
        except ValueError:
            pass
    for bad in ["-_8=", "+_8="]:
        try:
            auto ignored = base64.decode(bad)
            assert False
        except ValueError:
            pass
    assert base64.urlsafe_decode("+_8=") == bytes([251, 255])

    auto inputs = [b"", b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"]
    auto b64 = [b"", b"Zg==", b"Zm8=", b"Zm9v", b"Zm9vYg==", b"Zm9vYmE=", b"Zm9vYmFy"]
    for i in range(7):
        assert base64.b64encode(inputs[i]) == b64[i]
        assert base64.b64decode(b64[i]) == inputs[i]
        assert base64.standard_b64encode(s=inputs[i]) == b64[i]
        assert base64.standard_b64decode(s=b64[i]) == inputs[i]
        assert base64.urlsafe_b64encode(s=inputs[i]) == b64[i]
        assert base64.urlsafe_b64decode(s=b64[i]) == inputs[i]
    bytes binary = bytes([251, 255, 0, 128])
    assert base64.urlsafe_b64encode(binary) == b"-_8AgA=="
    assert base64.urlsafe_b64decode(s="+/8AgA==") == binary
    assert base64.urlsafe_b64decode(s="! -_8AgA==") == binary
    try:
        auto ignored = base64.urlsafe_b64decode("-_8AgA")
        assert False
    except ValueError:
        pass
    bytes mime_input = bytes([97 for i in range(114)])
    for length in [0, 56, 57, 58, 114]:
        bytes data = mime_input[:length]
        bytes wrapped = base64.encodebytes(s=data)
        assert base64.decodebytes(s=wrapped) == data
        if length == 0:
            assert wrapped == b""
        else:
            assert wrapped[76] == 10
            assert wrapped[-1] == 10
        if length == 58:
            assert wrapped[77:] == b"YQ==\n"
        if length == 114:
            assert len(wrapped) == 154

    auto b16 = [
        b"",
        b"66",
        b"666F",
        b"666F6F",
        b"666F6F62",
        b"666F6F6261",
        b"666F6F626172",
    ]
    auto b32 = [
        b"",
        b"MY======",
        b"MZXQ====",
        b"MZXW6===",
        b"MZXW6YQ=",
        b"MZXW6YTB",
        b"MZXW6YTBOI======",
    ]
    auto b32hex = [
        b"",
        b"CO======",
        b"CPNG====",
        b"CPNMU===",
        b"CPNMUOG=",
        b"CPNMUOJ1",
        b"CPNMUOJ1E8======",
    ]
    for i in range(7):
        assert base64.b16encode(s=inputs[i]) == b16[i]
        assert base64.b32encode(s=inputs[i]) == b32[i]
        assert base64.b32hexencode(s=inputs[i]) == b32hex[i]
        assert base64.b16decode(s=b16[i]) == inputs[i]
        assert base64.b32decode(s=b32[i]) == inputs[i]
        assert base64.b32hexdecode(s=b32hex[i]) == inputs[i]
    assert base64.b16decode(casefold=True, s="666f") == b"fo"
    assert base64.b32decode(casefold=True, s="mzxw6===") == b"foo"
    assert base64.b32hexdecode(casefold=True, s="cpnmu===") == b"foo"
    assert base64.b32decode(map01="L", s="M1======") == b"b"
    assert base64.b32decode(map01=b"I", s="M0======") == b"c"
    for bad in ["666f", "a", "6G", "é"]:
        try:
            auto ignored = base64.b16decode(bad)
            assert False
        except ValueError:
            pass
    for bad in ["mzxw6===", "M1======", "M0======", "MZXW6==", "MZXW=====", "MZ?W6==="]:
        try:
            auto ignored = base64.b32decode(bad)
            assert False
        except ValueError:
            pass
    for bad in ["cpnmu===", "CPNMU==", "CPNM=====", "CP?MU==="]:
        try:
            auto ignored = base64.b32hexdecode(bad)
            assert False
        except ValueError:
            pass
    for invalid_map in ["", "IL", "?"]:
        try:
            auto ignored = base64.b32decode("M1======", map01=invalid_map)
            assert False
        except ValueError:
            pass

    assert base64.a85encode(b=b"foobar") == b"AoDTs@<)"
    assert base64.b85encode(b=b"foobar") == b"W^Zp|VR8"
    assert base64.z85encode(b=b"foobar") == b"w]zP%vr8"
    assert base64.a85decode(b="AoDTs@<)") == b"foobar"
    assert base64.b85decode(b="W^Zp|VR8") == b"foobar"
    assert base64.z85decode(b="w]zP%vr8") == b"foobar"
    bytes special = bytes([0, 0, 0, 0, 32, 32, 32, 32, 0])
    assert base64.a85encode(adobe=True, wrapcol=5, b=special) == b"<~z+<\nVdL!!\n~>"
    assert base64.a85encode(adobe=True, b=b"") == b"<~~>"
    assert base64.a85encode(b=special, foldspaces=True, pad=True, adobe=True, wrapcol=5) == b"<~zyz\n~>"
    assert base64.a85decode(b"<~zy!!~>", adobe=True, foldspaces=True) == special
    assert base64.a85decode(b"z\t\x0by!!~>", adobe=True, foldspaces=True) == special
    assert base64.a85decode(ignorechars=b"v", b="zv!!") == bytes([0, 0, 0, 0, 0])
    assert base64.b85encode(pad=True, b=b"foo") == b"W^Zo*"
    assert base64.b85decode("W^Zo*") == bytes([102, 111, 111, 0])
    for bad in ["u", "uu", "uuuuu", "v", "!z", "y", "!!\x0c", "é"]:
        try:
            auto ignored = base64.a85decode(bad)
            assert False
        except ValueError:
            pass
    try:
        auto ignored = base64.a85decode("<~!!", adobe=True)
        assert False
    except ValueError:
        pass
    for bad in ["0", "~~~~~", "W^Zp| "]:
        try:
            auto ignored = base64.b85decode(bad)
            assert False
        except ValueError:
            pass
    for bad in ["0", "#####", "w]zP%~"]:
        try:
            auto ignored = base64.z85decode(bad)
            assert False
        except ValueError:
            pass

# === case: binary_infer_optional ===
# Binary expressions infer a generic type argument exactly as bare literals do
# (#1128), mirroring sema's binary result-type rules. The argument `2 - 5`
# parses as a subtraction, so monomorphization must type it `int64` to pin
# `Optional`'s `T`; an untyped `auto count = 2 - 5` binding then carries that
# type into a later constructor (the issue's exact shape). This pins the value
# *and inferred type* round-trips across the operator families: integer
# arithmetic stays `int64`, true division is `float64` (not the integer operand
# type, D-0024), mixed int/float promotes to `float64`, bitwise/shift stay
# `int64`, comparison/logical/membership are `bool`, and `+` on strings
# concatenates to `str`. Values are chosen to format exactly.
struct Box[T]:
    T item

def wrap[T](T x) -> Optional[T]:
    return Optional.Some(x)

def c1_main():
    # Integer arithmetic -> int64
    print(Optional.Some(2 - 5).unwrap())  # -3
    print(Optional.Some(2 + 3).unwrap())  # 5
    print(Optional.Some(4 * 3).unwrap())  # 12
    print(Optional.Some(7 // 2).unwrap())  # 3
    print(Optional.Some(7 % 3).unwrap())  # 1
    print(Optional.Some(2 ** 3).unwrap())  # 8
    # True division -> float64 (never the integer operand type, D-0024)
    print(Optional.Some(6 / 2).unwrap())  # 3.0
    # Float and mixed int/float arithmetic -> float64
    print(Optional.Some(2.5 + 1.0).unwrap())  # 3.5
    print(Optional.Some(3 + 0.5).unwrap())  # 3.5
    # Bitwise / shift -> int64
    print(Optional.Some(6 & 3).unwrap())  # 2
    print(Optional.Some(1 << 4).unwrap())  # 16
    # Comparison / logical / membership -> bool
    print(Optional.Some(2 < 5).unwrap())  # True
    print(Optional.Some(True and False).unwrap())  # False
    print(Optional.Some(3 in [1, 2, 3]).unwrap())  # True
    # `+` concatenation -> str
    print(Optional.Some("a" + "b").unwrap())  # ab
    # The auto-binding propagation path (the issue's exact shape)
    auto count = 2 - 5
    print(Optional.Some(count).unwrap())  # -3
    # General: the same inferer drives a user generic struct and a generic fn
    print(Box(2 - 5).item)  # -3
    print(wrap(10 - 1).unwrap())  # 9

# === case: csv_derive ===
# Golden fixture: @derive(Csv) record codec (D-0059 §4b, I#132), reusing the
# shared derive-walk core from @derive(Json). A struct maps to one CSV record
# (fields = columns, declaration order). to_csv quotes a field only when needed
# (comma/quote/newline); from_csv splits a record and parses each column to its
# field's scalar type. Booleans use Python's csv convention (True/False).

@derive(Csv)
struct Row:
    str city
    int64 pop
    bool capital
    float64 lat

def c2_main():
    # Encode: the city contains a comma, so it is quoted.
    auto r = Row(city="A,B", pop=100, capital=True, lat=1.5)
    print(r.to_csv())  # "A,B",100,True,1.5

    # Decode then re-encode (round-trip): a plain unquoted record.
    auto r2 = Row.from_csv("Paris,42,true,48.8")
    print(r2.to_csv())  # Paris,42,True,48.8

# === case: glob_fnmatch ===
# Golden fixture: fs.glob / fs.fnmatch (ticket #1033, D-0216). Builds a small
# tree under a fresh mkdtemp sandbox and exercises pure-string fnmatch plus
# single-level, recursive (**), and segment globs. glob returns paths RELATIVE
# to the root, sorted, so the output is deterministic. Cleans up with rmtree.


def c3_main():
    auto d = fs.mkdtemp()
    fs.write_file(os.path_join(d, "a.txt"), "")
    fs.write_file(os.path_join(d, "b.txt"), "")
    fs.write_file(os.path_join(d, "c.log"), "")
    fs.makedirs(os.path_join(d, "sub/deep"))
    fs.write_file(os.path_join(d, "sub/d.txt"), "")
    fs.write_file(os.path_join(d, "sub/e.log"), "")
    fs.write_file(os.path_join(d, "sub/deep/f.txt"), "")

    # fnmatch: whole-string shell-glob match.
    print(fs.fnmatch("a.txt", "*.txt"))  # True
    print(fs.fnmatch("a.log", "*.txt"))  # False
    print(fs.fnmatch("a.txt", "a.???"))  # True
    print(fs.fnmatch("ab", "[ab][ab]"))  # True
    print(fs.fnmatch("ac", "[!x]c"))  # True

    # glob: single-level *.txt (a.txt, b.txt).
    auto g1 = fs.glob("*.txt", d)
    print(len(g1))  # 2
    for i in range(0, len(g1)):
        print(g1[i])

    # glob: recursive **/*.txt across directory levels.
    auto g2 = fs.glob("**/*.txt", d)
    print(len(g2))  # 4
    for i in range(0, len(g2)):
        print(g2[i])

    # glob: an explicit segment (sub/*.log).
    auto g3 = fs.glob("sub/*.log", d)
    print(len(g3))  # 1
    print(g3[0])

    # no match -> empty list.
    print(len(fs.glob("*.md", d)))  # 0

    fs.rmtree(d)

# === case: io_fd ===
# Golden fixture: io — fd-based open/write/read/close (ticket #97). `close` is a
# reserved keyword (channel close), so the fd close is `io.close_fd`.
def c4_main():
    auto d = fs.mkdtemp()
    auto f = os.path_join(d, "io.txt")
    auto w = io.open(f, "w")
    print(io.write(w, "abcdef"))
    io.close_fd(w)
    auto r = io.open(f, "r")
    print(io.read(r, 3))
    print(io.read(r, 100))
    io.close_fd(r)
    os.remove(f)
    os.rmdir(d)

# === case: io_writer ===
# Golden fixture: io buffered writer / file object (#1071, D-0240) — the write
# twin of the #969 buffered reader. Exercises write/flush/close_ over a fresh
# mkdtemp sandbox, a round-trip read-back (fs.read_file and the #969
# io.reader/io.readall), a large write that bypasses the 8 KiB buffer, ordered
# buffered+large writes, the `with io.writer(fd) as w:` auto-close form (on
# normal exit and on unwind), and the catchable negatives (write-after-close,
# bad fd). Output is independent of the temp path, so it is deterministic across
# collectors and OSes.


# Build `unit` repeated `n` times (no str-repeat operator relied on).
def repeat(str unit, int64 n) -> str:
    auto out = ""
    for i in range(0, n):
        out = out + unit
    return out


def c5_main():
    auto d = fs.mkdtemp()

    # write -> flush -> close_, returning the byte count of each write.
    auto f1 = os.path_join(d, "out.txt")
    auto w = io.writer(io.open(f1, "w"))
    print(w.write("hello\n"))  # 6
    print(w.write("world"))  # 5
    w.flush()
    w.close_()

    # round-trip: read the whole file back with fs.read_file ...
    print(fs.read_file(f1))  # hello / world
    # ... and with the #969 buffered reader.
    auto r = io.reader(io.open(f1, "r"))
    print(io.readall(r))  # hello / world

    # large write (>= 8 KiB) takes the buffer-bypass path; byte count and file
    # size round-trip exactly.
    auto big = repeat(repeat("x", 100), 100)  # 10000 bytes
    auto f2 = os.path_join(d, "big.bin")
    auto w2 = io.writer(io.open(f2, "w"))
    print(w2.write(big))  # 10000
    w2.close_()
    print(fs.size(f2))  # 10000

    # mixed small-buffered + large writes keep output ordered end to end.
    auto f3 = os.path_join(d, "mixed.txt")
    auto w3 = io.writer(io.open(f3, "w"))
    w3.write("head:")
    w3.write(repeat(repeat("y", 100), 90))  # 9000 bytes, crosses the buffer
    w3.write(":tail")
    w3.close_()
    auto c3 = fs.read_file(f3)
    print(len(c3))  # 9010
    print(c3[0:5])  # head:
    print(c3[9005:9010])  # :tail

    # `with io.writer(fd) as w:` auto-closes (flush + close) on scope exit.
    auto f5 = os.path_join(d, "with.txt")
    with io.writer(io.open(f5, "w")) as ww:
        ww.write("one\n")
        ww.write("two")
    print(fs.read_file(f5))  # one / two

    # __exit__ runs even on unwind: the partial write is flushed before the
    # exception leaves the `with`.
    auto f6 = os.path_join(d, "unwind.txt")
    try:
        with io.writer(io.open(f6, "w")) as wu:
            wu.write("partial")
            raise "boom"
    except Exception:
        print("unwound")
    print(fs.read_file(f6))  # partial

    # write after close_ raises a catchable ValueError with a fixed message.
    auto f7 = os.path_join(d, "closed.txt")
    auto w7 = io.writer(io.open(f7, "w"))
    w7.write("x")
    w7.close_()
    try:
        w7.write("more")
    except Exception as e:
        print(e)  # I/O operation on closed writer
    # close_ is idempotent — a second close_ is a no-op (never raises).
    w7.close_()
    print("double-close ok")

    # a bad fd surfaces a catchable I/O error (#1800: at construction).
    try:
        auto wbad = io.writer(-1)
        wbad.write("data")
        wbad.flush()
    except Exception:
        print("bad fd caught")

    fs.rmtree(d)

# === case: open_builtin ===
# Golden fixture: the open() prelude built-in (#1388) — thin sugar over io.open.
# open(path) defaults mode "r"; open(path, mode) passes the mode through. The
# handle is the same int64 fd io.open returns (usable with io.read/write/
# close_fd), and the failure behaviour is identical: a missing path raises
# FileNotFoundError (catchable as OSError / Exception), a bad mode ValueError.
# Only fixed labels / lengths are printed, never the non-deterministic temp path.


def c6_main():
    auto d = fs.mkdtemp()
    auto f = os.path_join(d, "greet.txt")

    # open(path, "w") == io.open(path, "w"): write then close.
    auto w = io.open(f, "w")
    print(io.write(w, "helloworld"))  # 10
    io.close_fd(w)

    # open(path) defaults to mode "r".
    auto r = io.open(f, "r")
    print(io.read(r, 5))  # hello
    print(io.read(r, 100))  # world
    io.close_fd(r)

    # open(path, "r") explicit mode: same handle, reads the whole file.
    auto r2 = io.open(f, "r")
    print(io.read(r2, 100))  # helloworld
    io.close_fd(r2)

    # A missing path raises FileNotFoundError (catchable at every level).
    auto missing = os.path_join(d, "nope.txt")
    try:
        auto _bad = io.open(missing, "r")
    except FileNotFoundError:
        print("open-missing:filenotfound")
    try:
        auto _bad2 = io.open(missing, "r")
    except Exception:
        print("open-missing:exception")

    # A bad mode is a caller-input error -> ValueError.
    try:
        auto _bad3 = io.open(f, "zzz")
    except ValueError:
        print("open-badmode:valueerror")

    fs.rmtree(d)

# === case: path_split ===
# Golden fixture: os.path_split / os.path_splitext (ticket #1030, D-0219). Pure
# lexical path decomposition returning a (str, str) tuple (CPython os.path
# semantics). No filesystem access, so the output is deterministic. Brackets
# mark the empty-string results.


def c7_main():
    auto h, t = os.path_split("/a/b/c.txt")
    print(h)  # /a/b
    print(t)  # c.txt
    auto h2, t2 = os.path_split("c.txt")
    print("[" + h2 + "]")  # []
    print(t2)  # c.txt
    auto h3, t3 = os.path_split("/a/b/")
    print(h3)  # /a/b
    print("[" + t3 + "]")  # []
    auto h4, t4 = os.path_split("/")
    print(h4)  # /
    print("[" + t4 + "]")  # []

    auto r, e = os.path_splitext("/a/b.txt")
    print(r)  # /a/b
    print(e)  # .txt
    auto r2, e2 = os.path_splitext("/a/.bashrc")
    print(r2)  # /a/.bashrc
    print("[" + e2 + "]")  # []
    auto r3, e3 = os.path_splitext("a.b.c")
    print(r3)  # a.b
    print(e3)  # .c
    auto r4, e4 = os.path_splitext("a.")
    print(r4)  # a
    print(e4)  # .

# === case: request_source_inject ===
# Golden fixture: request-source parameter injection (I#959, D-0198) — the
# extension of the reflection-driven handler adapter (D-0092) that lets a
# framework declare request-derived parameter sources.
#
# A framework marks its extraction resolvers with `@request_source` (a core
# marker; the core recognizes the annotation, never the resolver names, so it
# stays framework-agnostic). A handler then declares a request-sourced parameter
# the FastAPI-canonical way — a default that calls such a resolver, e.g.
# `str id = Path()`, `int64 page = Num()`, `str sort = Query("asc")`. At the
# `@app.get` decoration site the adapter injects each by calling the resolver
# with `(request, "<param-name>", <marker args...>)`, drops the parameter from
# the `fn(Request) -> Response` seam, and tail-calls the handler — composing with
# `Depends(...)` in the same signature. The resolver gets the handler's
# pass-through Request; the parameter's declared type flows into the synthesized
# call so a non-`str` source (here `int64 page`) is typed end to end.
#
# `App.get` invokes the registered adapter with a constructed Request to prove
# the values are injected (not pulled off the request in the handler body):
#   * id   = Path(req, "id")        -> "abc"        (path param)
#   * page = Num(req, "page")       -> 7            (typed int64 source)
#   * sort = Query(req, "sort", …)  -> "desc"       (present query value)
#   * opt  = Query(req, "opt", …)   -> "fallback"   (absent -> forwarded default)
#   * db   = Depends(get_db)        -> DB("db42")   (dependency injection)

struct Request:
    str path
    dict[str, str] path_params
    dict[str, int64] nums
    dict[str, str] query

struct Response:
    str body

struct DB:
    str name

def get_db() -> DB:
    return DB("db42")

@request_source
def Path(Request req, str name) -> str:
    return req.path_params[name]

@request_source
def Num(Request req, str name) -> int64:
    return req.nums[name]

@request_source
def Query(Request req, str name, str fallback) -> str:
    if name in req.query:
        return req.query[name]
    return fallback

struct App:
    def get(self, str path, fn(Request) -> Response h):
        auto pp = {"id": "abc"}
        auto nm = {"page": 7}
        auto qq = {"sort": "desc"}
        Request req = Request(path, pp, nm, qq)
        fn(Request) -> Response f = h
        Response r = f(req)
        print(path + " -> " + r.body)

@app.get("/items/{id}")
def get_item(
    Request req,
    str id = Path(),
    int64 page = Num(),
    str sort = Query("asc"),
    str opt = Query("fallback"),
    DB db = Depends(get_db),
) -> Response:
    return Response(id + "|" + str(page) + "|" + sort + "|" + opt + "|" + db.name)

def c8_main():
    auto app = App()
    print("ready")

# === case: serde_binary_backend ===
# E6.2 (#1563) — a real binary format backend on the serde core.
#
# Validates the serde visitor model (#1562) end-to-end against REAL BYTES: a
# compact self-describing TLV binary codec implemented purely as a `Serializer` /
# `Deserializer` backend, driven by the same generic `serialize` / `deserialize`
# free functions — NO compiler change, NO per-codec special-casing. The serde core
# is re-declared here (it ships as a self-contained proof, not yet an importable
# module); E6.3 (the msgpack repo) is where the core must become importable.
#
# Wire format (deterministic, byte-checkable):
#   begin_struct = 0x10, end_struct = 0x11
#   int64  = 0x01 + 8 bytes big-endian (two's complement)
#   str    = 0x02 + 1-byte length + UTF-8 bytes
#   bool   = 0x03 + 1 byte (0/1)
# Field names are not written (positional; the decoder walks reflect fields in
# declaration order).

interface Serializer:
    def begin_struct(self)
    def field_name(self, str name)
    def emit_int(self, int64 v)
    def emit_str(self, str v)
    def emit_bool(self, bool v)
    def end_struct(self)

interface Deserializer:
    def begin_struct(self)
    def read_int(self, str field) -> int64
    def read_str(self, str field) -> str
    def read_bool(self, str field) -> bool
    def end_struct(self)

def serialize[T, S: Serializer](T value, S s):
    s.begin_struct()
    comptime for f in reflect.type_info(T).fields:
        s.field_name(comptime f.name)
        if f.ty.name == "int64":
            s.emit_int(reflect.field(value, comptime f.index))
        elif f.ty.name == "str":
            s.emit_str(reflect.field(value, comptime f.index))
        elif f.ty.name == "bool":
            s.emit_bool(reflect.field(value, comptime f.index))
        elif f.ty.kind.name == "struct":
            serialize(reflect.field(value, comptime f.index), s)
        else:
            comptime.error(f.span, "serialize: unsupported field kind")
    s.end_struct()

def deserialize[T, D: Deserializer](D d) -> T:
    auto out = reflect.construct(T)
    d.begin_struct()
    comptime for f in reflect.type_info(T).fields:
        if f.ty.name == "int64":
            reflect.set_field(out, comptime f.index, d.read_int(comptime f.name))
        elif f.ty.name == "str":
            reflect.set_field(out, comptime f.index, d.read_str(comptime f.name))
        elif f.ty.name == "bool":
            reflect.set_field(out, comptime f.index, d.read_bool(comptime f.name))
        else:
            comptime.error(f.span, "deserialize: unsupported field kind")
    d.end_struct()
    return out

# --- the binary backend -------------------------------------------------------
struct BinWriter:
    list[int64] buf = []

    def begin_struct(self):
        self.buf.append(16)

    def field_name(self, str name):
        pass

    def emit_int(self, int64 v):
        self.buf.append(1)
        for k in range(8):
            auto shift = (7 - k) * 8
            self.buf.append(v >> shift & 255)

    def emit_str(self, str v):
        self.buf.append(2)
        auto sb = bytes(v)
        self.buf.append(len(sb))
        for i in range(len(sb)):
            self.buf.append(sb[i])

    def emit_bool(self, bool v):
        self.buf.append(3)
        if v:
            self.buf.append(1)
        else:
            self.buf.append(0)

    def end_struct(self):
        self.buf.append(17)

    def done(self) -> bytes:
        return bytes(self.buf)

struct BinReader:
    bytes data = bytes([])
    int64 pos = 0

    def _byte(self) -> int64:
        auto b = self.data[self.pos]
        self.pos = self.pos + 1
        return b

    def begin_struct(self):
        auto _t = self._byte()

    def read_int(self, str field) -> int64:
        auto _t = self._byte()
        int64 v = 0
        for k in range(8):
            v = v << 8 | self._byte()
        return v

    def read_str(self, str field) -> str:
        auto _t = self._byte()
        auto n = self._byte()
        list[int64] raw = []
        for i in range(n):
            raw.append(self._byte())
        return str(bytes(raw), "utf-8")

    def read_bool(self, str field) -> bool:
        auto _t = self._byte()
        auto b = self._byte()
        return b == 1

    def end_struct(self):
        auto _t = self._byte()

# --- types under test ---------------------------------------------------------
struct Point:
    int64 x
    str label
    bool active

struct Edge:
    int64 n
    str s
    bool b

struct Msg:
    str text

struct Outer:
    int64 id
    Point p

def c9_main():
    # 1. Flat struct serializes to the exact wire bytes.
    auto p = Point(3, "hi", True)
    auto w = BinWriter()
    serialize(p, w)
    auto wire = w.done()
    print(wire == bytes([16, 1, 0, 0, 0, 0, 0, 0, 0, 3, 2, 2, 104, 105, 3, 1, 17]))

    # 2. ... and round-trips back through the same backend.
    auto p2 = deserialize[Point, BinReader](BinReader(wire, 0))
    print(p2.x == 3 and p2.label == "hi" and p2.active == True)

    # 3. Edge scalars (negative int two's-complement, empty string, False).
    auto e = Edge(-5, "", False)
    auto we = BinWriter()
    serialize(e, we)
    auto e2 = deserialize[Edge, BinReader](BinReader(we.done(), 0))
    print(e2.n == -5 and e2.s == "" and e2.b == False)

    # 4. A multi-byte UTF-8 string round-trips (length is in bytes, not codepoints).
    auto m = Msg("héllo")
    auto wm = BinWriter()
    serialize(m, wm)
    auto m2 = deserialize[Msg, BinReader](BinReader(wm.done(), 0))
    print(m2.text == "héllo")

    # 5. A nested struct field ENCODES as nested frames (byte-exact).
    auto o = Outer(7, Point(1, "q", False))
    auto wo = BinWriter()
    serialize(o, wo)
    print(
        wo.done() == bytes([16, 1, 0, 0, 0, 0, 0, 0, 0, 7, 16, 1, 0, 0, 0, 0, 0, 0, 0, 1, 2, 1, 113, 3, 0, 17, 17]),
    )

# === case: sys_basic ===
# Golden fixture: sys — stdio fds, argv presence, platform presence (ticket #97).
# Env-independent: asserts shapes (fd numbers, non-empty argv/platform), not
# values, so it is identical on Linux and macOS.
def c10_main():
    print(sys.stdin_fd())
    print(sys.stdout_fd())
    print(sys.stderr_fd())
    if len(sys.argv()) >= 1:
        print("has_argv")
    if len(sys.platform()) > 0:
        print("has_platform")

# === case: url_encoding ===
# Golden fixture: encoding/url — RFC-3986 percent-encoding + decoding and the
# AWS SigV4 query canonicalization variant (ticket #335). Covers unreserved
# pass-through, space + reserved escaping, UTF-8 multibyte (encoded byte-by-byte
# over the UTF-8 encoding), the path (keep-'/') form, lenient decode, a
# quote/unquote round-trip, and a real AWS canonical-query vector (supplied out
# of order, returned sorted and encoded).

def c11_main():
    # Unreserved set (RFC-3986 §2.3: A-Z a-z 0-9 - . _ ~) passes through.
    print(url.quote("AZaz09-._~"))  # AZaz09-._~

    # Space -> %20 (never '+') and reserved chars (incl. '/') are escaped,
    # UPPERCASE hex.
    print(url.quote("a b/c?d=e&f"))  # a%20b%2Fc%3Fd%3De%26f

    # quote_path keeps '/' as a path separator but still escapes the space.
    print(url.quote_path("/foo bar/baz"))  # /foo%20bar/baz

    # UTF-8 multibyte: each UTF-8 byte is percent-encoded. 'é' = C3 A9,
    # '€' = E2 82 AC.
    print(url.quote("café €"))  # caf%C3%A9%20%E2%82%AC

    # Round-trip: unquote is the exact inverse of quote over arbitrary bytes.
    auto s = "café / 100% built-in?"
    if url.unquote(url.quote(s)) == s:
        print("roundtrip-ok")
    else:
        print("roundtrip-FAIL")

    # Decode is lenient: a malformed/truncated '%' escape stays literal, and a
    # bare '+' is NOT a space under unquote.
    print(url.unquote("%zz-%2-a+b"))  # %zz-%2-a+b

    # unquote_plus additionally maps '+' -> space (form-encoded values).
    print(url.unquote_plus("a+b%20c"))  # a b c

    # encode_query builds "k=v" (dict order is unspecified, so a single pair
    # here keeps the fixture deterministic).
    auto one = {"q": "a b&c"}
    print(url.encode_query(one))  # q=a%20b%26c

    # canonical_query: SigV4 CanonicalQueryString. The params are supplied out
    # of order and come back sorted by encoded key (real AWS test-suite vector).
    auto ordered = {"Param2": "value2", "Param1": "value1"}
    print(url.canonical_query(ordered))  # Param1=value1&Param2=value2

    # A query-protocol request (STS ListUsers) whose value needs escaping; keys
    # sort A < D < V, the '/' and ' ' in the value become %2F and %20.
    auto sts = {"Version": "2011-06-15", "Action": "ListUsers", "Delimiter": "a/b c"}
    print(url.canonical_query(sts))
    # Action=ListUsers&Delimiter=a%2Fb%20c&Version=2011-06-15

# === case: url_parse ===
# Golden fixture: encoding/url — URL parse / build / query-reading / reference
# resolution (ticket #970, D-0209). Exhaustive companion to `url_encoding`
# (the percent codec). Covers:
#   A. url.split decomposition — scheme/userinfo/host/port/path/query/fragment,
#      IPv6 hosts, empty authority, scheme-relative + path-only refs, scheme
#      case-folding, absent port (-1).
#   B. build(split(s)) round-trips for normalized inputs.
#   C. url.build from a hand-built UrlParts (incl. IPv6 bracket re-wrapping).
#   D. url.parse_query — repeated keys, blank values, '+'/%XX decoding, lenient
#      malformed escapes, empty + empty-segment inputs.
#   E. url.parse_query_first — first value per key.
#   F. url.encode_query_multi — repeated-key encoder (single key => deterministic).
#   G. url.join — the RFC-3986 §5.4 normal + abnormal reference vectors.
#   H. an invalid port raises a catchable ValueError (eager, at split time).


def c12_main():
    # -- A. split --------------------------------------------------------------
    # Full authority: userinfo (user:pass), host, port, path, query, fragment.
    auto a = url.split("https://user:pass@example.com:8080/path/to?x=1&y=2#frag")
    print(
        f"{a.scheme}|{a.has_authority}|{a.userinfo}|{a.host}|{a.port}|{a.path}|{a.query}|{a.fragment}",
    )
    # IPv6 literal host: stored WITHOUT brackets, port after "]:".
    auto b = url.split("http://[::1]:9000/")
    print(
        f"{b.scheme}|{b.has_authority}|{b.userinfo}|{b.host}|{b.port}|{b.path}|{b.query}|{b.fragment}",
    )
    # No "//" => no authority; the '@' belongs to the path, port is -1.
    auto c = url.split("mailto:user@example.com")
    print(
        f"{c.scheme}|{c.has_authority}|{c.userinfo}|{c.host}|{c.port}|{c.path}|{c.query}|{c.fragment}",
    )
    # Scheme-relative reference ("//host/...").
    auto d = url.split("//cdn.example.com/lib.js")
    print(
        f"{d.scheme}|{d.has_authority}|{d.userinfo}|{d.host}|{d.port}|{d.path}|{d.query}|{d.fragment}",
    )
    # Path-only (no scheme, no authority).
    auto e = url.split("/a/b/c")
    print(
        f"{e.scheme}|{e.has_authority}|{e.userinfo}|{e.host}|{e.port}|{e.path}|{e.query}|{e.fragment}",
    )
    # Empty authority ("file:///path"): has_authority stays True, host empty.
    auto f = url.split("file:///etc/hosts")
    print(
        f"{f.scheme}|{f.has_authority}|{f.userinfo}|{f.host}|{f.port}|{f.path}|{f.query}|{f.fragment}",
    )
    # Scheme is case-folded to lowercase; the host keeps its case (netloc form).
    auto g = url.split("HTTPS://Example.COM/Path")
    print(
        f"{g.scheme}|{g.has_authority}|{g.userinfo}|{g.host}|{g.port}|{g.path}|{g.query}|{g.fragment}",
    )
    # Authority, no path / query / fragment.
    auto h = url.split("https://example.com")
    print(
        f"{h.scheme}|{h.has_authority}|{h.userinfo}|{h.host}|{h.port}|{h.path}|{h.query}|{h.fragment}",
    )

    # -- B. build(split(s)) round-trips (normalized inputs) --------------------
    print(
        url.build(url.split("https://user:pass@example.com:8080/path/to?x=1&y=2#frag")) == "https://user:pass@example.com:8080/path/to?x=1&y=2#frag",
    )
    print(url.build(url.split("http://[::1]:9000/")) == "http://[::1]:9000/")
    print(url.build(url.split("mailto:user@example.com")) == "mailto:user@example.com")
    print(
        url.build(url.split("//cdn.example.com/lib.js")) == "//cdn.example.com/lib.js",
    )
    print(url.build(url.split("/a/b/c")) == "/a/b/c")
    print(url.build(url.split("file:///etc/hosts")) == "file:///etc/hosts")
    print(url.build(url.split("https://example.com")) == "https://example.com")
    print(url.build(url.split("http://example.com/")) == "http://example.com/")

    # -- C. build from a hand-built UrlParts -----------------------------------
    auto p1 = UrlParts(
        scheme="https",
        has_authority=True,
        userinfo="",
        host="example.com",
        port=443,
        path="/search",
        query="q=zap",
        fragment="",
        netloc="",
    )
    print(url.build(p1))  # https://example.com:443/search?q=zap
    # IPv6 host (unbracketed) is re-wrapped in "[...]" on build.
    auto p2 = UrlParts(
        scheme="http",
        has_authority=True,
        userinfo="",
        host="::1",
        port=-1,
        path="/",
        query="",
        fragment="",
        netloc="",
    )
    print(url.build(p2))  # http://[::1]/
    # userinfo + fragment.
    auto p3 = UrlParts(
        scheme="ftp",
        has_authority=True,
        userinfo="anon",
        host="h",
        port=-1,
        path="/f",
        query="",
        fragment="top",
        netloc="",
    )
    print(url.build(p3))  # ftp://anon@h/f#top

    # -- D. parse_query (dict[str, list[str]]) ---------------------------------
    # Repeated key accumulates; a key with no '=' and an empty value are KEPT
    # with an empty string (Go url.ParseQuery form, blank-value-friendly).
    auto q = url.parse_query("a=1&b=2&a=3&c&d=")
    print(len(q["a"]))  # 2
    print(q["a"][0])  # 1
    print(q["a"][1])  # 3
    print(q["b"][0])  # 2
    print(len(q["c"]))  # 1
    auto cv = q["c"][0]
    print(f"[{cv}]")  # [] (blank)
    auto dv = q["d"][0]
    print(f"[{dv}]")  # [] (blank)
    # '+' -> space and %XX decoding (incl. UTF-8 multibyte).
    auto q2 = url.parse_query("name=John+Doe&city=S%C3%A3o%20Paulo")
    print(q2["name"][0])  # John Doe
    print(q2["city"][0])  # São Paulo
    # A malformed/truncated %XX is left literal (lenient, like url.unquote).
    auto q3 = url.parse_query("x=%zz&y=%2")
    print(q3["x"][0])  # %zz
    print(q3["y"][0])  # %2
    # Empty query and empty segments.
    print(len(url.parse_query("")))  # 0
    auto q4 = url.parse_query("&a=1&&b=2&")
    print(len(q4))  # 2
    print(q4["a"][0])  # 1
    print(q4["b"][0])  # 2

    # -- E. parse_query_first (dict[str, str]) ---------------------------------
    auto r = url.parse_query_first("a=1&a=2&b=3")
    print(r["a"])  # 1
    print(r["b"])  # 3

    # -- F. encode_query_multi (single key => deterministic order) -------------
    print(url.encode_query_multi({"tag": ["x", "y", "z"]}))  # tag=x&tag=y&tag=z
    print(url.encode_query_multi({"q": ["a b&c"]}))  # q=a%20b%26c
    # Round-trips a real dict[str, list[str]] straight from parse_query.
    print(url.encode_query_multi(url.parse_query("m=1&m=2")))  # m=1&m=2

    # -- G. join — RFC-3986 §5.4 reference-resolution vectors ------------------
    auto base = "http://a/b/c/d;p?q"
    print(url.join(base, "g"))  # http://a/b/c/g
    print(url.join(base, "./g"))  # http://a/b/c/g
    print(url.join(base, "g/"))  # http://a/b/c/g/
    print(url.join(base, "/g"))  # http://a/g
    print(url.join(base, "//g"))  # http://g
    print(url.join(base, "?y"))  # http://a/b/c/d;p?y
    print(url.join(base, "g?y"))  # http://a/b/c/g?y
    print(url.join(base, "#s"))  # http://a/b/c/d;p?q#s
    print(url.join(base, "g#s"))  # http://a/b/c/g#s
    print(url.join(base, ""))  # http://a/b/c/d;p?q
    print(url.join(base, ".."))  # http://a/b/
    print(url.join(base, "../g"))  # http://a/b/g
    print(url.join(base, "../.."))  # http://a/
    print(url.join(base, "../../g"))  # http://a/g
    print(url.join(base, "../../../g"))  # http://a/g  (excess ".." stays at root)
    print(url.join(base, "http://x/y/z"))  # http://x/y/z  (absolute ref wins)

    # -- H. an invalid port raises a catchable ValueError ----------------------
    try:
        auto bad = url.split("http://h:99999/")
        print(f"no-raise:{bad.port}")
    except Exception:
        print("bad-port-caught")
    try:
        auto bad2 = url.split("http://h:abc/")
        print(f"no-raise:{bad2.port}")
    except Exception:
        print("nonnumeric-port-caught")

# === case: url_unquote_errors ===
# Golden fixture: url.unquote / url.unquote_plus `errors` mode (#1242).
#
# The percent decoder interprets the decoded octets as UTF-8. The default,
# `errors="replace"`, substitutes U+FFFD for each maximal invalid subpart
# (matching CPython's `urllib.parse.unquote(errors="replace")` /
# `bytes.decode("utf-8","replace")` replacement counting), so leniently decoded
# W3C-baggage values never raise. `errors="strict"` instead validates the
# decoded octets as UTF-8 and raises a catchable ValueError on any invalid
# sequence, exactly like `str(bytes)`; an unrecognized `errors` name raises a
# catchable LookupError.


def c13_main():
    # --- replace mode: one U+FFFD per maximal invalid subpart ---
    # An isolated invalid lead byte (%FF) is a 1-byte subpart -> a single U+FFFD.
    assert url.unquote("A%FFB", errors="replace") == "A�B"
    assert len(url.unquote("A%FFB", errors="replace")) == 3
    assert url.unquote("%FE", errors="replace") == "�"
    print("replace-ok")

    # --- valid multibyte UTF-8 passes through unchanged under BOTH modes ---
    assert url.unquote("%C3%A9", errors="strict") == "é"  # é   (2-byte)
    assert url.unquote("%C3%A9") == "é"  # default (replace) agrees
    assert url.unquote("%E2%82%AC") == "€"  # €   (3-byte)
    assert url.unquote("%E2%82%AC", errors="replace") == "€"
    assert url.unquote("%F0%9F%98%80") == "\U0001F600"  # 😀  (4-byte)
    assert url.unquote("%F0%9F%98%80", errors="replace") == "\U0001F600"
    print("valid-ok")

    # --- truncated / overlong / surrogate -> correct U+FFFD counts ---
    assert len(url.unquote("%C3", errors="replace")) == 1  # truncated 2-byte
    assert len(url.unquote("%E2%82", errors="replace")) == 1  # truncated 3-byte
    assert len(url.unquote("%F0%9F%98", errors="replace")) == 1  # truncated 4-byte
    assert len(url.unquote("%C0%80", errors="replace")) == 2  # overlong 2-byte
    assert len(url.unquote("%E0%80%80", errors="replace")) == 3  # overlong 3-byte
    assert len(url.unquote("%ED%A0%80", errors="replace")) == 3  # surrogate U+D800
    print("edge-ok")

    # --- mixed valid + invalid text, and the `_plus` (+ -> space) variant ---
    assert url.unquote("x%FF%E2%82%ACy", errors="replace") == "x�€y"
    assert url.unquote_plus("a+b%FF", errors="replace") == "a b�"
    print("mixed-ok")

    # --- the DEFAULT (no `errors`) is replace (Python `unquote` parity): invalid
    #     UTF-8 becomes U+FFFD and never raises ---
    assert url.unquote("A%FFB") == "A�B"
    assert url.unquote_plus("a+b%FF") == "a b�"
    print("default-replace-ok")

    # --- `errors="strict"` opts into the raising decode (catchable ValueError) ---
    try:
        print(url.unquote("%FF", errors="strict"))
        print("strict-NO-RAISE")
    except ValueError:
        print("strict-raised")

    # --- strict passes valid multibyte through unchanged (no raise) ---
    assert url.unquote("%E2%82%AC", errors="strict") == "€"
    print("strict-valid-ok")

    # --- an unrecognized `errors` name raises a catchable LookupError
    # (`strict` / `replace` / `ignore` are the valid names, #1964) ---
    try:
        print(url.unquote("A", errors="bogus"))
        print("mode-NO-RAISE")
    except LookupError:
        print("mode-raised")

# === case: uuid_basic ===
# Golden fixture: the uuid module (#975, D-0232/D-0233) — RFC 4122 / RFC 9562
# UUIDs plus NanoID, and the Python-parity epic #1958 surface
# (#1953/#1954/#1955/#1956/#1957). UUID generation is random, so this asserts
# deterministic properties only: the module constant VALUES (NIL/MAX/NAMESPACE_*
# and the variant strings), repr, the full CPython accessor set over the fixed
# v1 DNS namespace UUID, the CPython-shaped version (Optional) / variant (str),
# every constructor round-tripping back to the DNS value, parse accepting every
# surface form (incl. uppercase), the ordering operators, deterministic uuid1
# node/clock_seq and getnode stability, the uuid6/7/8 version nibbles with uuid7
# monotonicity, and NanoID length + the single-character alphabet.
def c14_main():
    # #1955: NIL / MAX / the four Appendix C namespaces are VALUES, with the
    # canonical big-endian 8-4-4-4-12 string form.
    print(str(uuid.NIL))
    print(str(uuid.MAX))
    print(str(uuid.NAMESPACE_DNS))
    print(str(uuid.NAMESPACE_URL))
    print(str(uuid.NAMESPACE_OID))
    print(str(uuid.NAMESPACE_X500))
    # #1954: the variant classification strings, as module constants.
    print(uuid.RFC_4122)
    print(uuid.RESERVED_NCS)
    print(uuid.RESERVED_MICROSOFT)
    print(uuid.RESERVED_FUTURE)
    # #1955: repr is UUID('...').
    print(repr(uuid.NIL))
    # #1954: NIL / MAX are NOT RFC-4122, so version is None; variant is a string.
    print(uuid.NIL.version().unwrap_or(-1))
    print(uuid.NIL.version().is_none())
    print(uuid.NIL.variant())
    print(uuid.MAX.version().unwrap_or(-1))
    print(uuid.MAX.variant())
    # #1956: the DNS namespace is a fixed v1 RFC UUID — exercise EVERY accessor
    # (both int/hex/urn/bytes_le and the named integer fields).
    auto dns = uuid.NAMESPACE_DNS
    print(dns.int())
    print(dns.hex())
    print(dns.urn())
    print(dns.bytes_le().hex())
    print(dns.version().unwrap_or(-1))
    print(dns.variant())
    print(dns.time_low())
    print(dns.time_mid())
    print(dns.time_hi_version())
    print(dns.clock_seq_hi_variant())
    print(dns.clock_seq_low())
    print(dns.node())
    print(dns.clock_seq())
    print(dns.time())
    auto f0, f1, f2, f3, f4, f5 = dns.fields()
    print(f"{f0} {f1} {f2} {f3} {f4} {f5}")
    # #1955: every constructor form round-trips back to the DNS value.
    print(str(uuid.UUID("6ba7b810-9dad-11d1-80b4-00c04fd430c8")))
    print(str(uuid.UUID("6BA7B810-9DAD-11D1-80B4-00C04FD430C8")))
    print(str(uuid.from_bytes(dns.to_bytes())))
    print(str(uuid.from_bytes_le(dns.bytes_le())))
    print(str(uuid.from_int(dns.int())))
    print(str(uuid.from_fields(1806153744, 40365, 4561, 128, 180, 825973027016)))
    # Independent constructor vectors: little-endian byte order and a tiny int.
    print(str(uuid.from_bytes_le(bytes.fromhex("000102030405060708090a0b0c0d0e0f"))))
    print(str(uuid.from_int(bigint(1))))
    # Namespaced v3 (MD5) / v5 (SHA-1): the exact Python-docs python.org vectors.
    print(str(uuid.uuid3(uuid.NAMESPACE_DNS, "python.org")))
    print(str(uuid.uuid5(uuid.NAMESPACE_DNS, "python.org")))
    print(uuid.uuid3(uuid.NAMESPACE_DNS, "python.org").version().unwrap_or(-1))
    print(uuid.uuid5(uuid.NAMESPACE_DNS, "python.org").version().unwrap_or(-1))
    print(uuid.uuid5(uuid.NAMESPACE_DNS, "python.org").variant())
    # parse accepts the canonical, urn:uuid:, braced, and bare-32-hex forms,
    # all round-tripping to the same canonical string.
    print(str(uuid.parse("6ba7b810-9dad-11d1-80b4-00c04fd430c8")))
    print(str(uuid.parse("urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8")))
    print(str(uuid.parse("{6ba7b810-9dad-11d1-80b4-00c04fd430c8}")))
    print(str(uuid.parse("6ba7b8109dad11d180b400c04fd430c8")))
    # #1954: ordering operators compare the 128-bit value; equality via #0.
    print(uuid.NIL < uuid.NAMESPACE_DNS)
    print(uuid.NAMESPACE_DNS < uuid.MAX)
    print(uuid.MAX > uuid.NIL)
    print(uuid.NIL <= uuid.NIL)
    print(uuid.NAMESPACE_DNS >= uuid.NAMESPACE_DNS)
    print(uuid.NIL == uuid.from_int(bigint(0)))
    # uuid4: deterministic shape only (the value is random).
    auto u4 = uuid.uuid4()
    print(len(str(u4)))
    print(len(u4.hex()))
    print(len(u4.to_bytes()))
    print(u4.version().unwrap_or(-1))
    print(u4.variant())
    # Round-trip through parse, using the auto-derived structural equality.
    if uuid.parse(str(u4)) == u4:
        print("roundtrip-ok")
    else:
        print("roundtrip-fail")
    # #1957: uuid7 is strictly monotonic within a process (counter per ms).
    auto u7a = uuid.uuid7()
    auto u7b = uuid.uuid7()
    print(u7b > u7a)
    print(u7a.version().unwrap_or(-1))
    print(u7a.variant())
    print(uuid.uuid6().version().unwrap_or(-1))
    print(uuid.uuid8().version().unwrap_or(-1))
    # #1957: uuid1 with an explicit node + clock_seq is deterministic in those
    # fields (the timestamp is still live).
    auto u1 = uuid.uuid1(825973027016, 180)
    print(u1.node())
    print(u1.clock_seq())
    print(u1.version().unwrap_or(-1))
    print(u1.variant())
    # #1957: getnode is process-stable (and never a hardware MAC).
    print(uuid.getnode() == uuid.getnode())
    # NanoID: default 21 chars, custom size, custom alphabet + size, empty, and
    # the single-character alphabet (the one deterministic NanoID).
    print(len(uuid.nanoid()))
    print(len(uuid.nanoid(10)))
    print(len(uuid.nanoid("abc", 8)))
    print(len(uuid.nanoid("abc", 0)))
    print(uuid.nanoid("a", 5))
    # #2156: nanoid draws whole CHARACTERS, not bytes. A single-character
    # alphabet is the one deterministic NanoID at every UTF-8 width (1/2/3/4
    # bytes), and the result is always valid UTF-8 of exactly `size` characters.
    print(uuid.nanoid("Z", 4))
    print(uuid.nanoid("é", 5))
    print(uuid.nanoid("♥", 3))
    print(uuid.nanoid("🙂", 4))
    # len() is the CHARACTER count for a multibyte / mixed-width alphabet (a
    # byte-splitting bug would change the codepoint count and so this length).
    print(len(uuid.nanoid("é", 5)))
    print(len(uuid.nanoid("αβγ", 8)))
    print(len(uuid.nanoid("🙂😀🎉", 6)))
    # size == 0 still yields "" (length 0) for a multibyte alphabet.
    print(len(uuid.nanoid("é", 0)))
    # The 1..256 limit counts CHARACTERS: 256 two-byte characters (512 bytes) is
    # accepted, and the single distinct character makes the output deterministic.
    print(uuid.nanoid("é" * 256, 4))
    print(len(uuid.nanoid("é" * 256, 10)))
    # 257 characters raises the catchable ValueError (byte length is irrelevant).
    try:
        auto nano_too_long = uuid.nanoid("é" * 257, 4)
        print(nano_too_long)
    except ValueError:
        print("alphabet-too-long")
    # An empty alphabet and a negative size keep raising the catchable
    # ValueError (validation runs before any output is allocated).
    try:
        auto nano_empty = uuid.nanoid("", 4)
        print(nano_empty)
    except ValueError:
        print("empty-alphabet")
    try:
        auto nano_neg = uuid.nanoid("é", -1)
        print(nano_neg)
    except ValueError:
        print("negative-size")
    # Every character of a mixed-width result is a whole character of the
    # alphabet (1/2/3/4-byte), and the count matches the requested size.
    str nano_alpha = "aé♥🙂"
    str nano_mix = uuid.nanoid(nano_alpha, 40)
    assert len(nano_mix) == 40
    for nch in nano_mix:
        bool nfound = False
        for nac in nano_alpha:
            if nch == nac:
                nfound = True
        assert nfound
    print("membership-ok")

# === case: zlib_checksums ===
# Golden fixture: zlib.crc32 / zlib.adler32 known vectors (ticket #106).
#
# The CRC32 is the ISO/gzip CRC32 (polynomial 0x04C11DB7), NOT CRC32C. Vectors:
#   crc32("123456789")  = 0xCBF43926 = 3421780262  (the standard CRC check value)
#   crc32(fox sentence) = 0x414FA339 = 1095738169
#   crc32("")           = 0
#   adler32("Wikipedia")= 0x11E60398 = 300286872    (the canonical Adler-32 example)
#   adler32("123456789")= 152961502
#   adler32("")         = 1
# Both are returned as unsigned 32-bit values widened to int.
def c15_main():
    print(zlib.crc32("123456789"))
    print(zlib.crc32("The quick brown fox jumps over the lazy dog"))
    print(zlib.crc32(""))
    print(zlib.adler32("Wikipedia"))
    print(zlib.adler32("123456789"))
    print(zlib.adler32(""))

# === case: zlib_gzip_kwargs ===
# Golden fixture: zlib/gzip keyword & default argument binding (#998).
#
# compress/decompress accept keyword arguments, in any order, with the optional
# `level` filled by name or omitted entirely — all lowering to the same runtime
# call as the positional form, so decompress(compress(x)) stays byte-identical.
# Reordered keywords (`level` before `data`) must still place each value in the
# right slot. gzip shares the migrated check/lower path. The compressed length
# is intentionally not asserted (it varies by zlib build).
def c16_main():
    auto data = "the quick brown fox jumps over the lazy dog"
    # keyword data, default level (level omitted, filled by name)
    print(zlib.decompress(zlib.compress(data=data)))
    # keyword data + keyword level
    print(zlib.decompress(zlib.compress(data=data, level=9)))
    # reordered: level before data
    print(zlib.decompress(zlib.compress(level=1, data=data)))
    # gzip shares the path; keyword form
    print(gzip.decompress(gzip.compress(data=data, compresslevel=6)))
    # decompress bound by keyword too
    print(gzip.decompress(data=gzip.compress(data)))

# === case: zlib_gzip_roundtrip ===
# Golden fixture: zlib/gzip compress->decompress round-trips (ticket #106).
#
# Both framings must round-trip losslessly: decompress(compress(x)) == x for the
# zlib wrapper (RFC 1950, Adler-32) and the gzip wrapper (RFC 1952, ISO CRC32).
# The decompressed bytes are printed as text (the input is ASCII) and by length;
# the COMPRESSED length is intentionally not asserted (it varies by zlib build).
# The default level and an explicit level both round-trip, and empty input is
# well-defined. `import zlib`/`import gzip` are accepted but not required.
def c17_main():
    auto data = "Zap compression: the quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog."
    # zlib framing, default level.
    auto zb = zlib.decompress(zlib.compress(data))
    print(zb)
    print(len(zb))
    # gzip framing, default level.
    auto gb = gzip.decompress(gzip.compress(data))
    print(gb)
    print(len(gb))
    # An explicit compression level round-trips too (9 = best, 1 = fastest).
    print(zlib.decompress(zlib.compress(data, 9)))
    print(gzip.decompress(gzip.compress(data, 1)))
    # Empty input is well-defined (the wrapper framing still round-trips to "").
    print(len(zlib.decompress(zlib.compress(""))))
    print(len(gzip.decompress(gzip.compress(""))))

def main():
    print("== case: base64_vectors ==")
    c0_main()
    print("== case: binary_infer_optional ==")
    c1_main()
    print("== case: csv_derive ==")
    c2_main()
    print("== case: glob_fnmatch ==")
    c3_main()
    print("== case: io_fd ==")
    c4_main()
    print("== case: io_writer ==")
    c5_main()
    print("== case: open_builtin ==")
    c6_main()
    print("== case: path_split ==")
    c7_main()
    print("== case: request_source_inject ==")
    c8_main()
    print("== case: serde_binary_backend ==")
    c9_main()
    print("== case: sys_basic ==")
    c10_main()
    print("== case: url_encoding ==")
    c11_main()
    print("== case: url_parse ==")
    c12_main()
    print("== case: url_unquote_errors ==")
    c13_main()
    print("== case: uuid_basic ==")
    c14_main()
    print("== case: zlib_checksums ==")
    c15_main()
    print("== case: zlib_gzip_kwargs ==")
    c16_main()
    print("== case: zlib_gzip_roundtrip ==")
    c17_main()
