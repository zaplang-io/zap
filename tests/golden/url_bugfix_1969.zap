# Golden fixture: encoding/url parse/build/join bug fixes — epic #1969,
# sub-issues #1959 (build port overflow / range), #1960 (build authority/path
# corruption), #1961 (join relative-base mangling + authority rewrite), #1962
# (split input sanitising + bracketed-host validation; the NFKC confusable-netloc
# check lives in its own fixture url_nfkc_1962, alongside the Unicode-normalization
# subsystem that backs it), and #1963 (parse_query invalid-UTF-8 -> U+FFFD). Every expected value is
# the CPython 3.13 urllib.parse result (urlunsplit / urljoin / urlsplit /
# parse_qs). Exhaustive companion to the `url_parse` / `url_unquote_errors`
# cases in `tail_io_data`; exercises the walled-garden intent, not a minimum.

import url


def up(
    str scheme,
    bool auth,
    str ui,
    str host,
    int port,
    str path,
    str query,
    str frag,
) -> UrlParts:
    return UrlParts(
        scheme=scheme,
        has_authority=auth,
        userinfo=ui,
        host=host,
        port=port,
        path=path,
        query=query,
        fragment=frag,
        netloc="",
    )


def main():
    # ===== #1959: url.build port range / stack-buffer overflow =====
    # Valid boundaries and a mid value build normally (no overflow).
    print(url.build(up("http", True, "", "h", 0, "/", "", "")))  # http://h:0/
    print(url.build(up("http", True, "", "h", 65535, "/", "", "")))  # http://h:65535/
    print(url.build(up("http", True, "", "h", 8080, "/p", "", "")))  # http://h:8080/p
    print(url.build(up("http", True, "", "h", -1, "/", "", "")))  # http://h/ (absent)
    # Out-of-range / negative ports raise a catchable ValueError (previously a
    # 7+-digit port overflowed `char tmp[6]`; smaller invalids gave wrong output).
    for bad in [-2, 65536, 999999, 1000000, 9223372036854775807]:
        try:
            auto ign = url.build(up("http", True, "", "h", bad, "/", "", ""))
            print(f"NO-RAISE:{ign}")
        except ValueError:
            print("port-raise")
    # int64 min also raises.
    try:
        auto ign2 = url.build(
            up("http", True, "", "h", -9223372036854775807 - 1, "/", "", ""),
        )
        print(f"NO-RAISE:{ign2}")
    except ValueError:
        print("port-raise")
    # A large port with userinfo and an IPv6 host raises too (not only reg-name).
    try:
        auto ign3 = url.build(up("http", True, "u:p", "::1", 70000, "/", "", ""))
        print(f"NO-RAISE:{ign3}")
    except ValueError:
        print("port-raise")

    # ===== #1960: url.build authority / path corruption =====
    # Authority + a relative path inserts '/' instead of fusing into the host.
    print(url.build(up("http", True, "", "h", -1, "p", "", "")))  # http://h/p
    # A path starting "//" with no authority is guarded so it cannot re-parse as
    # an authority (Python urlunsplit).
    print(url.build(up("", False, "", "", -1, "//evil.com/x", "", "")))  # ////evil.com/x
    print(url.build(up("http", False, "", "", -1, "//evil.com/x", "", "")))  # http:////evil.com/x
    # A non-empty host with has_authority=False emits the authority (not dropped).
    print(url.build(up("https", False, "", "example.com", -1, "/p", "", "")))  # https://example.com/p
    # split -> build -> split is stable for the relative-path authority case.
    auto st = url.split(url.build(up("http", True, "", "h", -1, "p", "", "")))
    print(f"{st.host}|{st.path}")  # h|/p

    # ===== #1961: url.join relative base + authority passthrough =====
    print(url.join("a/b", "../c"))  # c
    print(url.join("a/b/c", "../../d"))  # d
    print(url.join("", "../g"))  # ../g
    print(url.join("", "a/./b"))  # a/./b
    print(url.join("", "/a/../b"))  # /a/../b
    print(url.join("http://a/", "http://h:99999/x"))  # http://h:99999/x
    print(url.join("http://a/", "//h:abc/x"))  # http://h:abc/x
    print(url.join("http://h:abc/d", "e"))  # http://h:abc/e
    print(url.join("http://h:0080/d", "e"))  # http://h:0080/e
    print(url.join("http://h:/d", "e"))  # http://h:/e
    print(url.join("http://@h/d", "e"))  # http://@h/e
    print(url.join("http://[v1.abc]/d", "e"))  # http://[v1.abc]/e
    # A malformed bracketed host in a join operand raises (shared with #1962).
    try:
        auto jbad = url.join("http://[::1]foo/d", "e")
        print(f"NO-RAISE:{jbad}")
    except ValueError:
        print("join-raise")
    # RFC-3986 §5.4 vectors still resolve unchanged (regression guard).
    print(url.join("http://a/b/c/d;p?q", "g"))  # http://a/b/c/g
    print(url.join("http://a/b/c/d;p?q", "../../../g"))  # http://a/g
    print(url.join("http://a/b/c/d;p?q", "//g"))  # http://g
    print(url.join("http://a/b/c/d;p?q", "?y"))  # http://a/b/c/d;p?y
    print(url.join("http://a/b/c/d;p?q", "#s"))  # http://a/b/c/d;p?q#s

    # ===== #1962: split input sanitising + bracketed-host validation =====
    # Leading C0 control / space is stripped; the scheme is then recognised.
    auto a = url.split(" http://h/p")
    print(f"{a.scheme}|{a.host}|{a.path}")  # http|h|/p
    auto tb = url.split("\thttp://h/p")
    print(f"{tb.scheme}|{tb.host}|{tb.path}")  # http|h|/p
    # Interior tab / CR / LF are removed anywhere in the URL.
    auto it = url.split("ht\ttp://h/p")
    print(f"{it.scheme}|{it.host}|{it.path}")  # http|h|/p
    auto nl = url.split("http://ex\nample.com/")
    print(nl.host)  # example.com
    auto cl = url.split("http://h/p\r\nX: y")
    print(cl.path)  # /pX: y
    # Valid bracketed IPv6 / zone-id / IPvFuture hosts still parse.
    auto v6 = url.split("http://[::1]:9000/")
    print(f"{v6.host}|{v6.port}")  # ::1|9000
    auto v6b = url.split("http://[2001:db8::1]/")
    print(v6b.host)  # 2001:db8::1
    auto zn = url.split("http://[fe80::1%25eth0]/")
    print(zn.host)  # fe80::1%25eth0
    # Malformed bracketed hosts raise a catchable ValueError.
    for badurl in ["http://[::1/", "http://[::1]foo/", "http://[abc]/"]:
        try:
            auto bs = url.split(badurl)
            print(f"NO-RAISE:{bs.host}")
        except ValueError:
            print("bracket-raise")

    # ===== #1963: parse_query invalid-UTF-8 percent escapes -> U+FFFD =====
    auto q1 = url.parse_query("a=%FF")
    print(q1["a"][0] == "\ufffd")  # True (not the raw 0xFF byte)
    print(len(q1["a"][0]))  # 1 (one replacement codepoint)
    auto q2 = url.parse_query("a=%E2%82")  # truncated 3-byte sequence
    print(q2["a"][0] == "\ufffd")  # True
    auto q3 = url.parse_query("%C3=%80")  # both key and value invalid
    print(q3["\ufffd"][0] == "\ufffd")  # True (key replaced too)
    print(len(url.parse_query("k=%ED%A0%80")["k"][0]))  # 3 (surrogate U+D800)
    print(len(url.parse_query("k=%C0%80")["k"][0]))  # 2 (overlong 2-byte)
    auto q4 = url.parse_query("k=%00")
    print(q4["k"][0] == "\u0000")  # True (NUL is valid UTF-8)
    auto q5 = url.parse_query("k=%C3%A9")  # valid multibyte unchanged
    print(q5["k"][0] == "é")  # True
    # The first-value reader shares the decoder.
    auto q6 = url.parse_query_first("a=%FF")
    print(q6["a"] == "\ufffd")  # True
