# Golden fixture: an explicit `str(bytes, "utf-8")` decode raises a clear,
# catchable error on invalid UTF-8 (ticket #337; #1459 decode form). 0xff is
# never a valid UTF-8 lead byte, so the strict decode fails. (Since #2178, the
# 1-arg `str(bytes)` renders the `b'…'` repr and never decodes — the decode is
# the explicit 2-arg form exercised here.)
def main():
    print("before")
    auto bad = bytes([255, 254])
    print(str(bad, "utf-8"))
    print("after")
