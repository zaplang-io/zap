# Golden fixture: encoding/url Python-parity additions — epic #1969, PR2
# (sub-issues #1964 quote safe=/quote_plus/unquote_to_bytes/errors=ignore,
# #1965 urlencode ordered-pairs + form mode + safe=, #1966 parse_qsl + options,
# #1967 WHATWG-style accessors, #1968 urldefrag/urlparse/urlunparse +
# allow_fragments). Every expected value is the CPython 3.13 urllib.parse
# result. Exhaustive by intent (the walled garden), not a minimum.

import url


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
