# Golden fixture: url.split NFKC confusable-netloc check — epic #1969,
# sub-issue #1962, the piece held for the Unicode-normalization subsystem. This
# is CPython 3.13 `urlsplit` `_checknetloc`: a non-ASCII authority that gains a
# `/?#@:` delimiter under NFKC normalization raises a catchable ValueError, so a
# full-width `＠`/`／`/`＃`/`：`/`？` or an expanding confusable (`℀`->`a/c`,
# `℅`->`c/o`) cannot smuggle an authority delimiter past the parser. Legitimate
# non-ASCII IDN hosts (münchen.example, 한국.example) and ASCII authorities are
# unaffected. Every expected value is the CPython 3.13 urllib.parse result.
# Exhaustive companion to url_bugfix_1969; exercises the walled-garden intent.

import url


def main():
    # ===== confusables that raise (NFKC introduces a `/?#@:` delimiter) =====
    # Full-width forms map to their ASCII delimiter; expanding letter-likes split.
    auto confusables = [
        "http://a＠evil.com/",  # ＠ -> @
        "http://a＃@evil.com/",  # ＃ -> #   (the #1962 table row)
        "http://a／b/",  # ／ -> /
        "http://x℀y/",  # ℀ -> a/c  (introduces '/')
        "http://a：b/",  # ： -> :
        "http://a？b/",  # ？ -> ?
        "http://℅x/",  # ℅ -> c/o  (introduces '/')
    ]
    for bad in confusables:
        try:
            auto r = url.split(bad)
            print(f"NO-RAISE:{r.host}")
        except ValueError:
            print("reject")

    # ===== legitimate non-ASCII IDN authorities pass (no new delimiter) =====
    auto m = url.split("http://münchen.example/")
    print(f"{m.scheme}|{m.host}|{m.path}")  # http|münchen.example|/
    auto u = url.split("http://über.example/p")
    print(f"{u.scheme}|{u.host}|{u.path}")  # http|über.example|/p
    auto k = url.split("http://한국.example/")  # 한국 (already NFKC-stable)
    print(f"{k.scheme}|{k.host}|{k.path}")  # http|한국.example|/

    # ===== ASCII authorities are on the fast path, never touched =====
    auto a = url.split("http://user@host:80/path")
    print(f"{a.host}:{a.port}")  # host:80
    auto p = url.split("http://xn--mnchen-3ya.example/")  # ascii punycode
    print(f"{p.scheme}|{p.host}|{p.path}")  # http|xn--mnchen-3ya.example|/
