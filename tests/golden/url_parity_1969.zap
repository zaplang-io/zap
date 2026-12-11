# Golden fixture: encoding/url Python-parity additions — epic #1969, PR2
# (sub-issues #1964 quote safe=/quote_plus/unquote_to_bytes/errors=ignore,
# #1965 urlencode ordered-pairs + form mode + safe=, #1966 parse_qsl + options,
# #1967 WHATWG-style accessors, #1968 urldefrag/urlparse/urlunparse +
# allow_fragments). Every expected value is the CPython 3.13 urllib.parse
# result. Exhaustive by intent (the walled garden), not a minimum.

import url


# Render an Optional[str] accessor result: the string, or "<none>" for absent.
def showopt(Optional[str] o) -> str:
    match o:
        case Optional.Some(x):
            return x
        case Optional.None:
            return "<none>"


def main():
    # ===== #1964: quote(safe=) / quote_plus / unquote_to_bytes / errors=ignore =====
    # quote with an explicit `safe` set keeps those bytes literal; the default
    # (safe="") still encodes '/' and space -> %20 (SigV4-compatible, D-0056).
    print(url.quote("a b/c:d", safe=":/"))  # a%20b/c:d
    print(url.quote("a b/c"))  # a%20b%2Fc
    print(url.quote("~-._Az09"))  # ~-._Az09 (all unreserved)
    print(url.quote("/p q", safe="/"))  # /p%20q
    print(url.quote("ü€"))  # %C3%BC%E2%82%AC (multibyte)
    print(url.quote(""))  # (empty)
    # quote_plus: space -> '+', and form-unsafe bytes percent-encoded. A space is
    # always '+' even when ' ' is in `safe` (CPython quotes with safe+' ').
    print(url.quote_plus("a b/c+"))  # a+b%2Fc%2B
    print(url.quote_plus("a b/c", safe="/"))  # a+b/c
    print(url.quote_plus("x y", safe=" "))  # x+y
    print(url.quote_plus("a&b=c"))  # a%26b%3Dc
    print(url.quote_plus(""))  # (empty)
    # unquote_to_bytes: %XX -> raw octets, NO UTF-8 step, NO '+' mapping.
    print(len(url.unquote_to_bytes("%FF%00a")))  # 3
    print(len(url.unquote_to_bytes("%zz")))  # 3 (malformed % kept literal)
    print(len(url.unquote_to_bytes("a+b")))  # 3 ('+' not mapped)
    print(str(url.unquote_to_bytes("caf%c3%a9"), "utf-8"))  # café
    # unquote errors="ignore": drop each invalid UTF-8 subpart.
    print(url.unquote("a%FFb", errors="ignore"))  # ab
    print(url.unquote("%FF%FE", errors="ignore"))  # (empty)
    print(url.unquote("caf%c3%a9", errors="ignore"))  # café

    # ===== #1965: encode_query ordered pairs + form mode + safe= =====
    # Ordered list[(str,str)] input: caller order and interleaved repeats kept.
    # The default is still %20 (D-0056 divergence from Python's `+`); plus=True
    # selects the application/x-www-form-urlencoded form.
    print(url.encode_query([("b", "2"), ("a", "x y"), ("b", "3")]))  # b=2&a=x%20y&b=3
    print(url.encode_query([("b", "2"), ("a", "x y"), ("b", "3")], plus=True))  # b=2&a=x+y&b=3
    print(url.encode_query({"q": "a b"}))  # q=a%20b
    print(url.encode_query({"q": "a b"}, plus=True))  # q=a+b
    print(url.encode_query([("p", "a/b c")], safe="/"))  # p=a/b%20c
    print(url.encode_query([("p", "a/b c")], plus=True, safe="/"))  # p=a/b+c
    print(url.encode_query([]))  # (empty)
    print(url.encode_query([("k", "")]))  # k=
    print(url.encode_query([("", "v")]))  # =v
    print(url.encode_query([("a", "b&c=d")]))  # a=b%26c%3Dd
    print(url.encode_query([("a", "b&c=d")], plus=True))  # a=b%26c%3Dd

    # ===== #1966: parse_qsl + options (keep_blank/strict/max/separator) =====
    # Ordered pairs, caller order + interleaved repeats preserved.
    for p in url.parse_qsl("b=2&a=1&b=3"):
        print(f"{p[0]}={p[1]}")
    print("--")
    # Zap keeps blank values by default (D-0209, differs from Python's False).
    for p in url.parse_qsl("a=1&b=&c"):
        print(f"{p[0]}={p[1]}")
    print("--")
    for p in url.parse_qsl("a=1&b=&c", keep_blank_values=False):
        print(f"{p[0]}={p[1]}")
    print("--")
    for p in url.parse_qsl("a=1;b=2", separator=";"):
        print(f"{p[0]}={p[1]}")
    print("--")
    for p in url.parse_qsl("a+b=c%20d"):
        print(f"{p[0]}={p[1]}")
    print(len(url.parse_qsl("")))  # 0
    print(len(url.parse_qsl("a=1&b=2", max_num_fields=2)))  # 2
    try:
        auto bad = url.parse_qsl("a=1&b=2", max_num_fields=1)
        print(f"NO-RAISE:{len(bad)}")
    except ValueError:
        print("qsl-raise")
    try:
        auto bad2 = url.parse_qsl("a=1&c", strict_parsing=True)
        print(f"NO-RAISE:{len(bad2)}")
    except ValueError:
        print("qsl-raise")
    # parse_query / parse_query_first keep the #970 dict shape; the nested
    # list[str] value reads back correctly (#625 widening).
    auto d = url.parse_query("a=1&a=2")
    print(len(d))  # 1
    print(d["a"][0])  # 1
    print(d["a"][1])  # 2
    print(url.parse_query_first("a=1&a=2")["a"])  # 1
    print(len(url.parse_query("a=1&b=&c", keep_blank_values=False)))  # 1

    # ===== #1967: WHATWG accessors (netloc/hostname/username/password) + split opts =====
    auto a = url.split("HTTP://User:Pw@EXample.COM:80/x")
    print(a.netloc)  # User:Pw@EXample.COM:80
    print(a.hostname())  # example.com (ASCII-lowercased; host field keeps case)
    print(showopt(a.username()))  # User
    print(showopt(a.password()))  # Pw
    auto b = url.split("//h/p")
    print(b.netloc)  # h
    print(b.hostname())  # h
    print(showopt(b.username()))  # <none>
    print(showopt(b.password()))  # <none>
    auto c = url.split("http://@h/p")
    print(c.netloc)  # @h
    print(showopt(c.username()))  # (empty: present but blank)
    print(showopt(c.password()))  # <none>
    auto d2 = url.split("http://u@h/p")
    print(showopt(d2.username()))  # u
    print(showopt(d2.password()))  # <none>
    # split scheme default (used verbatim; only a URL-derived scheme is lowered).
    print(url.split("//h/p", scheme="https").scheme)  # https
    print(url.split("//h/p", scheme="HTTPS").scheme)  # HTTPS
    print(url.split("http://h/x", scheme="ftp").scheme)  # http (URL scheme wins)
    # allow_fragments=False keeps '#...' in the path / query.
    auto e = url.split("http://h/p#f", allow_fragments=False)
    print(f"{e.path}|{e.fragment}")  # /p#f|
    auto g = url.split("http://h/a?q#f", allow_fragments=False)
    print(f"{g.path}|{g.query}|{g.fragment}")  # /a|q#f|

    # ===== #1968: defrag / parse / unparse + allow_fragments on join =====
    auto df = url.defrag("http://h/p?q#f")
    print(f"{df.url}|{df.fragment}")  # http://h/p?q|f
    auto df2 = url.defrag("http://h/p")
    print(f"{df2.url}|{df2.fragment}")  # http://h/p| (no fragment)
    # urlparse adds the legacy ;params component (ParseResult vs SplitResult).
    auto pr = url.parse("http://h/a;x=1?q=2#f")
    print(f"{pr.scheme}|{pr.netloc}|{pr.path}|{pr.params}|{pr.query}|{pr.fragment}")
    # params only for uses_params schemes; mailto keeps ';x' in the path.
    auto pr2 = url.parse("mailto:a@b;x")
    print(f"{pr2.path}|{pr2.params}")  # a@b;x|
    # unparse round-trips (params reinserted before urlunsplit).
    print(url.unparse(url.parse("http://h/a;x=1?q=2#f")))  # http://h/a;x=1?q=2#f
    # ParseResult carries the WHATWG accessors too.
    print(url.parse("http://u:p@h/x").hostname())  # h
    # allow_fragments=False on join keeps '#...' in the path.
    print(url.join("http://h/a", "b#f", allow_fragments=False))  # http://h/b#f
    print(url.join("http://h/a", "b#f"))  # http://h/b#f
