# Golden fixture: json.load / json.dump over the in-memory streams
# (zaplang-io/zap#2509). json.load reads an io.StringIO (text) or an io.BytesIO
# (UTF-8 bytes, optional BOM) from the current position to the end; json.dump
# writes to an io.StringIO at its current position. The expected output is
# CPython 3.13's for the same operations (json.dump to a BytesIO is a
# compile-time error in Zap, a TypeError in CPython, so it is pinned by the
# sema tests instead).

import io


def compact(JsonValue v) -> str:
    return json.dumps(v, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def main():
    # --- dump to a StringIO, then getvalue / tell / load back ---------------------
    auto buf = io.StringIO()
    auto doc = json.loads("{\"b\": [1, 2], \"a\": null, \"c\": \"é\"}")
    json.dump(doc, buf, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    print("dump=" + buf.getvalue())
    print("tell=" + str(buf.tell()))
    buf.seek(0)
    print("load=" + compact(json.load(buf)))
    print("tell after load=" + str(buf.tell()))
    # A second load at the end sees no document.
    try:
        json.load(buf)
        print("no error")
    except json.JSONDecodeError as e:
        print("at end: " + e.msg + " pos=" + str(e.pos))

    # --- indent / sort_keys / ensure_ascii through dump ---------------------------
    auto pretty = io.StringIO()
    auto nested = json.loads(
        "{\"z\": {\"y\": [true, false]}, \"a\": 1.5, \"é\": \"😀\"}",
    )
    json.dump(
        nested,
        pretty,
        indent=2,
        sort_keys=True,
        separators=(",", ": "),
        ensure_ascii=True,
    )
    print(pretty.getvalue())
    print("pretty tell=" + str(pretty.tell()))
    pretty.seek(0)
    print("pretty load=" + compact(json.load(fp=pretty)))

    auto tabbed = io.StringIO()
    json.dump(
        fp=tabbed,
        obj=json.loads("[1, [2, []], {}]"),
        indent="\t",
        separators=(",", ": "),
    )
    print(repr(tabbed.getvalue()))

    # --- dump writes at the current position, after existing text -----------------
    auto prefixed = io.StringIO("head:")
    prefixed.seek(0, io.SEEK_END)
    json.dump((1, "x"), prefixed, separators=(",", ":"))
    print("prefixed=" + prefixed.getvalue())
    # A native value passed by CPython's keyword `obj` (#2520), in any order.
    auto native = io.StringIO()
    json.dump(fp=native, obj=(2, ["y", "z"]), separators=(",", ":"))
    json.dump(obj={"k": [1.5]}, fp=native, separators=(",", ":"))
    print("native=" + native.getvalue())
    # ... and overwrites in the middle like any write.
    auto middle = io.StringIO("0123456789")
    middle.seek(2)
    json.dump(7, middle)
    print("middle=" + middle.getvalue() + " tell=" + str(middle.tell()))

    # --- newline translation applies to dump's text -------------------------------
    auto crlf = io.StringIO(newline="\r\n")
    json.dump([1, 2], crlf, indent=1, separators=(",", ": "))
    print(repr(crlf.getvalue()))
    crlf.seek(0)
    print("crlf load=" + compact(json.load(crlf)))

    # --- dump a decoded DOM; round trip through two buffers -----------------------
    auto first = io.StringIO("{\"k\": [1, 2.5, \"s\", null, true]}")
    auto dom = json.load(first)
    auto second = io.StringIO()
    json.dump(dom, second, sort_keys=True, separators=(",", ":"))
    print("dom dump=" + second.getvalue())
    second.seek(0)
    print("dom equal=" + str(json.load(second) == dom))

    # --- load from a partly-read StringIO -----------------------------------------
    auto partial = io.StringIO("garbage [3, 4]")
    print("skipped=" + repr(partial.read(8)))
    print("partial=" + compact(json.load(partial)))
    print("partial tell=" + str(partial.tell()))

    # --- parse_float through a StringIO and a BytesIO -----------------------------
    auto dec = json.load(io.StringIO("[1.10, 2]"), parse_float="decimal")
    print("decimal=" + json.dumps(dec))
    auto bdec = json.load(io.BytesIO(b"1.250"), parse_float="decimal")
    print("bytes decimal=" + json.dumps(bdec))

    # --- BytesIO: UTF-8, optional BOM, partly read --------------------------------
    auto raw = io.BytesIO(b"{\"a\": [1, \"\xc3\xa9\"]}")
    print("bytes=" + compact(json.load(raw)))
    print("bytes tell=" + str(raw.tell()))
    auto bom = io.BytesIO(b"\xef\xbb\xbf[\"bom\"]")
    print("bom=" + compact(json.load(bom)))
    auto bpartial = io.BytesIO(b"xx{\"n\": 5}")
    print("bskipped=" + repr(bpartial.read(2)))
    print("bpartial=" + compact(json.load(bpartial)))
    # The BOM only counts at the start of what json reads.
    auto later_bom = io.BytesIO(b"ab\xef\xbb\xbf7")
    later_bom.read(2)
    print("later bom=" + compact(json.load(later_bom)))
    # Bytes encoded from dumps round-trip through a BytesIO.
    auto encoded = io.BytesIO()
    encoded.write(json.dumps({"q": "é"}, ensure_ascii=False).encode())
    encoded.seek(0)
    print("encoded=" + compact(json.load(encoded)))

    # --- error cases ---------------------------------------------------------------
    # A StringIO starting with a BOM is rejected, as for a str.
    try:
        json.load(io.StringIO(str(chr(65279)) + "[1]"))
        print("no error")
    except json.JSONDecodeError as e:
        print("str bom: " + e.msg + " pos=" + str(e.pos))
    # Malformed text reports CPython's message and position.
    try:
        json.load(io.StringIO("[1,]"))
        print("no error")
    except json.JSONDecodeError as e:
        print("text: " + e.msg + " pos=" + str(e.pos) + " doc=" + repr(e.doc))
    try:
        json.load(io.BytesIO(b"{\"a\" 1}"))
        print("no error")
    except json.JSONDecodeError as e:
        print("bytes: " + e.msg + " pos=" + str(e.pos))
    # An empty buffer has no document.
    try:
        json.load(io.StringIO())
        print("no error")
    except json.JSONDecodeError as e:
        print("empty str: " + e.msg + " pos=" + str(e.pos))
    try:
        json.load(io.BytesIO())
        print("no error")
    except json.JSONDecodeError as e:
        print("empty bytes: " + e.msg + " pos=" + str(e.pos))
    # A JSONDecodeError is a ValueError.
    try:
        json.load(io.StringIO("nul"))
        print("no error")
    except ValueError:
        print("decode error is a ValueError")
    # Bytes that are not UTF-8 raise UnicodeDecodeError.
    try:
        json.load(io.BytesIO(b"\"\xff\""))
        print("no error")
    except UnicodeDecodeError as e:
        print("utf8: " + str(e))
    # parse_float other than "float" / "decimal" is a ValueError.
    try:
        json.load(io.StringIO("1.5"), parse_float="exact")
        print("no error")
    except json.JSONDecodeError:
        print("wrong class")
    except ValueError:
        print("parse_float rejected")
    # A closed buffer raises ValueError for load and dump.
    auto closed = io.StringIO("[1]")
    closed.close_()
    try:
        json.load(closed)
        print("no error")
    except ValueError:
        print("load closed StringIO: ValueError")
    try:
        json.dump([1], closed)
        print("no error")
    except ValueError:
        print("dump closed StringIO: ValueError")
    auto bclosed = io.BytesIO(b"[1]")
    bclosed.close_()
    try:
        json.load(bclosed)
        print("no error")
    except ValueError:
        print("load closed BytesIO: ValueError")
    # A value dump cannot encode leaves the buffer untouched: Zap encodes the
    # whole document before writing (CPython with allow_nan=False also raises
    # before its first write for a bare NaN).
    auto untouched = io.StringIO("keep")
    try:
        json.dump(float("nan"), untouched)
        print("no error")
    except ValueError:
        print(
            "nan rejected, buffer=" + untouched.getvalue() + " tell=" + str(untouched.tell()),
        )
