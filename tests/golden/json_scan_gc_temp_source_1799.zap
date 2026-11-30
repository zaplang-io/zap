# #1799 — a `JsonScanner` keeps its source string reachable and valid across
# moving collections, even when the source is a temporary that goes out of scope
# before the scan runs.
#
# `make_scanner` builds a source string (`["hello", "world"]`) and returns only
# the scanner over it; nothing else references that string afterwards. The old
# cursor held a raw interior pointer into the source and allocated itself in a
# pointer-free leaf, so under the precise moving Immix collector the source could
# be reclaimed (nothing kept it live) or relocated (the raw pointer not updated)
# while the scanner was still being iterated — a use-after-move. The fix stores
# the source in a precisely-traced slot, so it stays live and the slot is
# rewritten on relocation.
#
# We churn the string/atomic heap and force collections between constructing the
# scanner and draining it, then read the decoded string tokens back. The decoded
# bytes come straight from the (possibly relocated) source, so recovering
# "hello" and "world" intact is the real assertion. Output is deterministic — no
# heap-byte counts (non-deterministic across collectors).

def churn(int64 n):
    for i in range(0, n):
        auto s = "zzzzzzzzzzzzzzzzzzzz" + str(i)
        auto t = [s, s]


def make_scanner(str body) -> JsonScanner:
    return json.scan("[" + body + "]")


def main():
    auto sc = make_scanner("\"hello\", \"world\"")
    gc.collect()
    churn(100000)
    gc.collect()
    list[str] got = []
    for t in sc:
        match t:
            case JsonToken.Str(s):
                got.append(s)
            case _:
                pass
    print(len(got))
    for s in got:
        print(s)
