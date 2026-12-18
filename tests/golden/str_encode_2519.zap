# Golden fixture: str.encode(encoding="utf-8", errors="strict") -> bytes and
# bytes / bytearray(source, encoding, errors) (zaplang-io/zap#2519). Codecs:
# utf-8, ascii and latin-1 with CPython's aliases; handlers strict, replace,
# ignore, xmlcharrefreplace and backslashreplace; UnicodeEncodeError and
# LookupError with CPython's messages. The expected output is CPython 3.13's.


def show(str label, bytes b):
    print(label + " " + repr(b) + " len=" + str(len(b)))


def try_encode(str label, str s, str enc, str errors):
    try:
        show(label, s.encode(enc, errors))
    except UnicodeEncodeError as e:
        print(label + " UnicodeEncodeError: " + str(e))
    except LookupError as e:
        print(label + " LookupError: " + str(e))


def main():
    auto text = "héllo €😀"

    # --- utf-8 (the default) and its aliases ----------------------------------------
    show("default", text.encode())
    show("empty", "".encode())
    for name in ["utf-8", "UTF-8", "utf8", "UTF8", "utf_8", "u8", "utf", " Utf-8 ", "cp65001"]:
        show("utf-8 alias " + repr(name), text.encode(name))
    # utf-8 never fails, so even an unknown handler is not consulted.
    show("utf-8 bogus handler", text.encode("utf-8", "bogus"))
    auto b = "ABC".encode()
    print("index " + str(b[0]) + " " + str(b[1]) + " " + str(b[2]))
    print("round trip " + str(text.encode(), "utf-8"))

    # --- ascii and latin-1 ------------------------------------------------------------
    show("ascii", "plain".encode("ascii"))
    for name in ["ascii", "US-ASCII", "us", "646", "ANSI_X3.4-1968"]:
        show("ascii alias " + repr(name), "ok".encode(name))
    show("latin-1", "héllo".encode("latin-1"))
    for name in ["latin-1", "latin1", "LATIN_1", "iso-8859-1", "ISO8859-1", "l1", "latin", "cp819", "8859"]:
        show("latin-1 alias " + repr(name), "é".encode(name))
    print("latin-1 round trip " + str("ÿé".encode("latin-1"), "latin-1"))
    # An ascii-only string never consults the handler.
    show("ascii bogus handler", "plain".encode("ascii", "bogus"))

    # --- error handlers ---------------------------------------------------------------
    for handler in ["strict", "replace", "ignore", "xmlcharrefreplace", "backslashreplace", "surrogateescape", "surrogatepass", "bogus"]:
        try_encode("ascii " + handler, text, "ascii", handler)
        try_encode("latin-1 " + handler, text, "latin-1", handler)
    # Positions count characters; a run of unencodable characters is reported as
    # a range, a single one by its escape.
    try_encode("run", "ab日本語cd", "ascii", "strict")
    try_encode("single", "abc\x80", "ascii", "strict")
    try_encode("first of two runs", "é-ü", "ascii", "strict")
    try_encode("latin-1 bmp", "x€", "latin-1", "strict")
    try_encode("latin-1 astral", "😀", "latin-1", "strict")
    try_encode("ascii at 0", "ÿ", "ascii", "strict")
    try_encode(
        "backslash forms",
        "\x7f\x80\xffĀ￿\U00010000",
        "ascii",
        "backslashreplace",
    )
    try_encode("xml forms", "\x80￿\U0010ffff", "ascii", "xmlcharrefreplace")

    # --- unknown encodings ------------------------------------------------------------
    try_encode("unknown", "x", "utf-9", "strict")
    try_encode("unknown empty", "x", "", "strict")

    # --- keyword forms -----------------------------------------------------------------
    show("kw encoding", "é".encode(encoding="latin-1"))
    show("kw errors", "é".encode(errors="replace"))
    show("kw both", "é".encode(errors="replace", encoding="ascii"))

    # --- bytes(source, encoding, errors) / bytearray ----------------------------------
    show("bytes(s, enc)", bytes("é€", "utf-8"))
    show("bytes(s, enc, errors)", bytes("é€", "ascii", "ignore"))
    show("bytes kw", bytes(source="é", encoding="latin-1"))
    show(
        "bytes kw order",
        bytes(errors="xmlcharrefreplace", encoding="ascii", source="é"),
    )
    auto ba = bytearray("héllo", "latin-1")
    ba.append(33)
    print("bytearray " + repr(bytes(ba)) + " len=" + str(len(ba)))
    show(
        "bytearray kw",
        bytes(bytearray("€", encoding="ascii", errors="backslashreplace")),
    )
    try:
        bytes("é", "ascii")
        print("no error")
    except UnicodeEncodeError as e:
        print("bytes strict UnicodeEncodeError: " + str(e))
    try:
        bytearray("é", "nope")
        print("no error")
    except LookupError as e:
        print("bytearray LookupError: " + str(e))

    # --- hierarchy -----------------------------------------------------------------------
    try:
        "é".encode("ascii")
        print("no error")
    except ValueError as e:
        print("caught as ValueError: " + str(e))
    try:
        "é".encode("klingon")
        print("no error")
    except ValueError:
        print("wrong: LookupError is not a ValueError")
    except LookupError:
        print("unknown encoding is a LookupError")
