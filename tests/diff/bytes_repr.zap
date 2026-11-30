# diff: match
# print/str/repr of a `bytes` value renders CPython's quoted-escaped `b'...'`
# bytes-repr (#2178, epic #2171). CPython has no decoding `__str__` on `bytes`:
# `str(b"ab")`, `repr(b"ab")`, `print(b"ab")`, and an f-string field all yield
# `b'ab'`. Escaping matches CPython exactly: printable ASCII (0x20..0x7e) passes
# through, `\t`/`\n`/`\r`/`\\` use short forms, every other byte (C0 controls,
# DEL, and all >= 0x80) uses `\xNN`, and quote selection prefers single quotes,
# switching to double only when the value contains a single quote but no double.
# An explicit decode stays the 2-arg `str(bytes, encoding)` form and still
# yields plain text (see also str_decode.zap).
def main():
    # The issue repro: concatenation works; the rendering is what changed.
    bytes a = b"ab"
    bytes b = b"ab"
    print(a + b)  # b'abab'
    # Bare print, str(), and repr() all agree.
    print(b"ab")  # b'ab'
    print(str(b"ab"))  # b'ab'
    print(repr(b"ab"))  # b'ab'
    # Empty bytes.
    print(b"")  # b''
    print(str(b""))  # b''
    # Non-printable bytes: NUL and 0xff both escape as \xNN.
    print(bytes([0, 255]))  # b'\x00\xff'
    # Short escapes for tab/newline/cr/backslash (9, 10, 13, 92).
    print(bytes([9, 10, 13, 92]))  # b'\t\n\r\\'
    # A single quote but no double -> double-quoted, single passes through.
    print(b"it's")  # b"it's"
    # A double quote but no single -> single-quoted, double passes through.
    print(bytes([97, 34, 98]))  # b'a"b'
    # Both quotes present -> single-quoted, the single quote is escaped.
    print(bytes([39, 34]))  # b'\'"'
    # High bytes never pass through (unlike str repr), always \xNN.
    print(bytes([128, 200, 254]))  # b'\x80\xc8\xfe'
    # An f-string field renders the repr form, matching CPython.
    auto bb = b"ab"
    print(f"{bb}")  # b'ab'
    # An explicit decode still yields plain text, unchanged by #2178.
    print(str(b"hi", "utf-8"))  # hi
    print(str(bytes([99, 97, 116]), "utf-8"))  # cat
