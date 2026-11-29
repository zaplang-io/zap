# `Any` boxing + moving-GC soundness (epic #1724, issue #1725).
#
# Box values of several payload shapes into `Any` locals — a tagged-inline
# scalar and `None` (stored inline in `data`, no allocation), and heap-shaped
# `str`/`list` payloads (a heap pointer in `data`). Then churn the GC heap and
# force collections while those `Any` locals are live across the safepoints, and
# use them again afterwards so each is spilled as an aggregate root. The moving
# collector must trace an `Any` value through its `zap_desc_any` descriptor (the
# conditional `ZAP_TD_ANY` walk): skip the inline scalar/None `data` word, and
# trace + relocate the heap `str`/`list` `data` word. A missed or mis-traced
# word would corrupt the heap and crash here.
#
# Unbox (`x as T`) is #1727, so the payloads are not read back; this fixture
# proves the box lowers and runs and that the `Any` GC rooting is sound. Output
# is a fixed sentinel — no heap-byte assertions (non-deterministic across
# collectors).

@dynamic
def keep(Any x) -> Any:
    return x

def churn(int64 n):
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]

def main():
    Any scalar = Any(42)
    Any flag = Any(True)
    Any text = Any("a reasonably long heap-allocated string payload")
    Any items = Any([10, 20, 30, 40, 50])
    Any nothing = Any(None)

    churn(100000)
    gc.collect()
    gc.collect()

    # Keep each `Any` (and its heap payload) live across the collections so the
    # aggregate-root `ZAP_TD_ANY` tracing is exercised, not optimized away.
    auto s2 = keep(scalar)
    auto f2 = keep(flag)
    auto t2 = keep(text)
    auto i2 = keep(items)
    auto n2 = keep(nothing)

    churn(100000)
    gc.collect()

    auto s3 = keep(s2)
    auto t3 = keep(t2)
    auto i3 = keep(i2)
    auto n3 = keep(n2)

    print("ok")
