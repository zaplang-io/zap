# `Any`-in-container moving-GC soundness (epic #1724, issue #1728). A
# `list[Any]` and a `dict[str, Any]` hold mixed payloads — a tagged-inline
# scalar, `None` (both stored inline in `data`, no trace), and heap-shaped
# str / list / struct payloads (a heap pointer in `data`). Churn the GC heap
# and force collections while both containers are live, then unbox every
# payload afterwards. The moving collector must trace each container's element
# cell as a boxed `Any` (the conditional `ZAP_TD_ANY` walk: skip an inline
# scalar / None `data` word; trace + relocate a heap `data` word) and keep the
# nested payloads reachable. A missed or mis-traced word corrupts the heap and
# crashes here. Output is a fixed sentinel — no heap-byte assertions (those are
# non-deterministic across collectors).
struct Point:
    int64 x
    int64 y

def churn(int64 n):
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]

def main():
    list[Any] xs = [
        Any(42),
        Any("a heap string payload that must survive"),
        Any([1, 2, 3, 4, 5]),
        Any(Point(7, 9)),
        Any(None),
    ]
    dict[str, Any] obj = {
        "n": Any(100),
        "s": Any("another heap payload"),
        "xs": Any([10, 20, 30]),
    }

    churn(100000)
    gc.collect()
    gc.collect()
    churn(100000)
    gc.collect()

    print(xs[0] as int64)
    print(xs[1] as str)
    auto il = xs[2] as list[int64]
    print(il[4])
    auto p = xs[3] as Point
    print(p.x + p.y)
    print(isinstance(xs[4], int64))
    print(obj["n"] as int64)
    print(obj["s"] as str)
    auto ol = obj["xs"] as list[int64]
    print(ol[2])
