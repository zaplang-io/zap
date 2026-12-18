# Golden fixture: str(bytes, encoding, errors) decode with CPython's codec
# names, exceptions and messages (zaplang-io/zap#2523): the same alias lookup as
# str.encode (#2519), LookupError for an unknown encoding or handler (the
# handler only when a byte needs it), UnicodeDecodeError with CPython's message
# for a strict failure, and the replace / ignore / backslashreplace handlers.
# The expected output is CPython 3.13's, except the one line marked below.


def try_decode(str label, bytes b, str enc, str errors):
    try:
        print(label + " " + repr(str(b, enc, errors)))
    except UnicodeDecodeError as e:
        print(label + " UnicodeDecodeError: " + str(e))
    except LookupError as e:
        print(label + " LookupError: " + str(e))
    except TypeError as e:
        print(label + " TypeError: " + str(e))


def main():
    auto text = bytes([104, 195, 169, 108, 108, 111, 32, 226, 130, 172])  # "héllo €"

    # --- encoding names --------------------------------------------------------------
    for name in ["utf-8", "UTF-8", "utf8", "utf_8", "U8", "utf", " Utf-8 ", "cp65001"]:
        try_decode("utf-8 alias " + repr(name), text, name, "strict")
    for name in ["ascii", "US-ASCII", "us", "646", "ANSI_X3.4-1968"]:
        try_decode("ascii alias " + repr(name), b"ok", name, "strict")
    for name in ["latin-1", "latin1", "LATIN_1", "iso-8859-1", "ISO8859-1", "l1", "latin", "cp819", "8859"]:
        try_decode("latin-1 alias " + repr(name), bytes([233, 255]), name, "strict")
    for name in ["utf-9", "", "klingon", "cp1252x"]:
        try_decode("unknown " + repr(name), b"x", name, "strict")

    # --- utf-8 strict: CPython's message for each kind of bad sequence ---------------
    try_decode("invalid start", bytes([97, 255, 98]), "utf-8", "strict")
    try_decode("lone continuation", bytes([128]), "utf-8", "strict")
    try_decode("overlong lead", bytes([192, 128]), "utf-8", "strict")
    try_decode("bad continuation", bytes([226, 40, 161]), "utf-8", "strict")
    try_decode("partial then bad", bytes([226, 130, 40]), "utf-8", "strict")
    try_decode("truncated", bytes([97, 226, 130]), "utf-8", "strict")
    try_decode("truncated lead", bytes([240]), "utf-8", "strict")
    try_decode("surrogate", bytes([237, 160, 128]), "utf-8", "strict")
    try_decode("above max", bytes([244, 144, 128, 128]), "utf-8", "strict")
    try_decode("overlong 3", bytes([224, 128, 128]), "utf-8", "strict")
    try_decode("after multibyte", bytes([195, 169, 255]), "utf-8", "strict")
    auto top = str(bytes([244, 143, 191, 191]), "utf-8")
    print("max ok len=" + str(len(top)) + " ord=" + str(ord(top[0])))
    try_decode("empty", b"", "utf-8", "strict")

    # --- utf-8 handlers ----------------------------------------------------------------
    auto messy = bytes([97, 255, 226, 130, 98, 237, 160, 128, 99, 240, 159, 152])
    for handler in ["replace", "ignore", "backslashreplace"]:
        try_decode("utf-8 " + handler, messy, "utf-8", handler)
    # A handler is consulted only when a byte cannot be decoded.
    try_decode("valid bogus handler", text, "utf-8", "bogus")
    try_decode("invalid bogus handler", messy, "utf-8", "bogus")
    try_decode("valid xmlcharrefreplace", text, "utf-8", "xmlcharrefreplace")
    try_decode("invalid xmlcharrefreplace", messy, "utf-8", "xmlcharrefreplace")
    try_decode("surrogatepass strict", bytes([255]), "utf-8", "surrogatepass")

    # --- ascii -----------------------------------------------------------------------------
    auto high = bytes([104, 200, 201, 105, 255])
    for handler in ["strict", "replace", "ignore", "backslashreplace", "bogus"]:
        try_decode("ascii " + handler, high, "ascii", handler)
    try_decode("ascii first byte", bytes([128]), "ascii", "strict")

    # --- latin-1 never fails, whatever the handler ----------------------------------------
    auto lat = str(bytes([0, 127, 128, 255]), "latin-1", "bogus")
    for ch in lat:
        print("latin-1 ord " + str(ord(ch)))

    # --- hierarchy and defaults ------------------------------------------------------------
    try:
        str(bytes([255]), "utf-8")
        print("no error")
    except ValueError as e:
        print("decode error is a ValueError: " + str(e))
    try:
        str(b"x", "nope")
        print("no error")
    except ValueError:
        print("wrong: LookupError is not a ValueError")
    except LookupError:
        print("unknown encoding is a LookupError")
    # Round trip with str.encode under the same names.
    for name in ["utf-8", "latin-1", "ascii"]:
        print(name + " round trip " + repr(str("plain".encode(name), name)))
    print("latin-1 round trip " + repr(str("ÿé".encode("L1"), "ISO_8859-1")))
    # Zap-only line: surrogateescape cannot produce a lone surrogate in a Zap str,
    # so it acts as strict (CPython returns '\udcff').
    try_decode("surrogateescape", bytes([255]), "utf-8", "surrogateescape")
