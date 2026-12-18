# diff: match
# str.encode / bytes(str, encoding) / str(bytes, encoding) raise CPython's
# exception types with CPython's messages (#2519, #2523): UnicodeEncodeError and
# UnicodeDecodeError for a strict failure, LookupError for an unknown encoding or
# a consulted unknown handler, and TypeError for xmlcharrefreplace on decode.
def show_encode(str s, str enc, str errors):
    try:
        print(s.encode(enc, errors))
    except UnicodeEncodeError as e:
        print("UnicodeEncodeError", str(e))
    except LookupError as e:
        print("LookupError", str(e))


def show_decode(bytes b, str enc, str errors):
    try:
        print(repr(str(b, enc, errors)))
    except UnicodeDecodeError as e:
        print("UnicodeDecodeError", str(e))
    except LookupError as e:
        print("LookupError", str(e))
    except TypeError as e:
        print("TypeError", str(e))


def main():
    show_encode("a\u00e9b", "ascii", "strict")
    show_encode("ab\u65e5\u672c", "ascii", "strict")
    show_encode("x\u20ac", "latin-1", "strict")
    show_encode("a\u00e9", "ascii", "replace")
    show_encode("a\u00e9", "ascii", "xmlcharrefreplace")
    show_encode("a\u00e9", "ascii", "backslashreplace")
    show_encode("a\u00e9", "ascii", "bogus")
    show_encode("plain", "ascii", "bogus")
    show_encode("x", "utf-9", "strict")
    show_encode("\u00e9", "UTF8", "strict")
    show_decode(bytes([97, 255]), "utf-8", "strict")
    show_decode(bytes([97, 226, 130]), "utf-8", "strict")
    show_decode(bytes([226, 130, 40]), "utf-8", "strict")
    show_decode(bytes([200]), "ascii", "strict")
    show_decode(bytes([97, 255]), "utf-8", "backslashreplace")
    show_decode(bytes([255]), "utf-8", "bogus")
    show_decode(bytes([104]), "utf-8", "bogus")
    show_decode(bytes([255]), "utf-8", "xmlcharrefreplace")
    show_decode(bytes([104]), "cp1252x", "strict")
    show_decode(bytes([104, 105]), "US-ASCII", "strict")
    print(bytes("\u00e9", "latin-1"))
    try:
        "\u00e9".encode("ascii")
    except ValueError:
        print("encode error is a ValueError")
    try:
        str(bytes([255]), "utf-8")
    except ValueError:
        print("decode error is a ValueError")
