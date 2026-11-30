# Golden fixture: the http client rejects CR/LF/NUL (and other illegal
# characters) in the method, URL and caller header name/value BEFORE anything is
# dialed or sent (#1973). Each attempt must raise a catchable `ValueError`; none
# may reach the network, so the bogus unroutable port 9 is never contacted. If a
# vector were NOT rejected the client would instead try to connect (and raise a
# non-ValueError that these handlers do not catch), failing the fixture loudly.
#
# Every injection position is exercised with CR, LF, CRLF and NUL, plus the
# position-specific extras (space / ':' are non-token in a method or header
# name; a space or control char is illegal in a URL). A clean request through
# the same entry points is covered by the roundtrip / redirect fixtures.

def try_url(str u) -> str:
    try:
        http.get(u)
        return "SENT"
    except ValueError:
        return "rejected"

def try_method(str m) -> str:
    try:
        http.request(m, "http://127.0.0.1:9/ok", "")
        return "SENT"
    except ValueError:
        return "rejected"

def try_header_name(str name) -> str:
    try:
        http.get("http://127.0.0.1:9/ok", {name: "ok"})
        return "SENT"
    except ValueError:
        return "rejected"

def try_header_value(str value) -> str:
    try:
        http.get("http://127.0.0.1:9/ok", {"X-A": value})
        return "SENT"
    except ValueError:
        return "rejected"

def main():
    # --- header value: CR, LF, CRLF, NUL ---
    print("hv-cr " + try_header_value("1\rX"))
    print("hv-lf " + try_header_value("1\nX"))
    print("hv-crlf " + try_header_value("1\r\nX-Injected: yes"))
    print("hv-nul " + try_header_value("1\0X"))

    # --- header name: CR, LF, CRLF, NUL, space, colon ---
    print("hn-cr " + try_header_name("X\rA"))
    print("hn-lf " + try_header_name("X\nA"))
    print("hn-crlf " + try_header_name("X-A: 1\r\nX-Injected"))
    print("hn-nul " + try_header_name("X\0A"))
    print("hn-space " + try_header_name("X A"))
    print("hn-colon " + try_header_name("X:A"))

    # --- method: CR, LF, CRLF, NUL, space ---
    print("m-cr " + try_method("GET\r"))
    print("m-lf " + try_method("GET\n"))
    print("m-crlf " + try_method("GET /admin HTTP/1.1\r\nX:"))
    print("m-nul " + try_method("GET\0"))
    print("m-space " + try_method("GE T"))

    # --- URL: CR, LF, CRLF, NUL, space ---
    print("u-cr " + try_url("http://127.0.0.1:9/a\rb"))
    print("u-lf " + try_url("http://127.0.0.1:9/a\nb"))
    print("u-crlf " + try_url("http://127.0.0.1:9/a HTTP/1.1\r\nX: y"))
    print("u-nul " + try_url("http://127.0.0.1:9/a\0b"))
    print("u-space " + try_url("http://127.0.0.1:9/a b"))
