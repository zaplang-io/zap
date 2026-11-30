# #1799 — a `JsonScanner` stays valid when it is stored in an aggregate (a
# struct field and a list element) and held live across several collections
# before it is drained.
#
# The scanner (and, through its traced `src` slot, the source string) is reached
# only via the aggregate root here, so this exercises the spill/aggregate-root
# tracing path rather than a bare local. A missed trace of the cursor's source
# slot would let the source be reclaimed or relocated under the churn, and
# draining the scanner afterwards would read freed/moved bytes.

struct Held:
    JsonScanner sc
    str label


def churn(int64 n):
    for i in range(0, n):
        auto s = "payload-payload-payload" + str(i)
        auto t = [s, s, s]


def count_tokens(JsonScanner sc) -> int64:
    auto n = 0
    for t in sc:
        n = n + 1
    return n


def main():
    auto h = Held(sc=json.scan("[\"aa\", \"bbb\", \"cccc\"]"), label="kept")
    list[JsonScanner] box = [json.scan("[10, 20, 30, 40]")]

    churn(80000)
    gc.collect()
    churn(80000)
    gc.collect()

    # Drain the struct-held scanner: recover its decoded strings intact.
    list[str] got = []
    for t in h.sc:
        match t:
            case JsonToken.Str(s):
                got.append(s)
            case _:
                pass
    print(h.label)
    print(len(got))
    for s in got:
        print(s)

    # Drain the list-held scanner: its token count must be exact.
    print(count_tokens(box[0]))
