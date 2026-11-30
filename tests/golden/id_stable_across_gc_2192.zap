# `id(x)` survives collection (#2192): under the precise, MOVING collector an
# object may be relocated, so its identity must migrate with it and stay
# unchanged. Here a long string (the movable `strobj` case the evacuator can
# relocate) and a list (a header marked in place) are `id`-tagged, then the heap
# is churned and collected while both stay live; their ids must be identical
# before and after. Only the stability relations are printed — no id value and
# no heap-byte count (those are non-deterministic).
def churn(int64 n):
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]
        auto h = "churn churn churn churn churn churn churn"

def main():
    auto s = "a reasonably long heap-allocated string payload for id() #2192"
    auto xs = [10, 20, 30, 40, 50]
    auto s_before = id(s)
    auto xs_before = id(xs)
    churn(100000)
    gc.collect()
    gc.collect()
    auto s_after = id(s)
    auto xs_after = id(xs)
    # The identity survived the collections (relocation included for the string,
    # the movable case).
    print(s_before == s_after)
    print(xs_before == xs_after)
    # `id` agrees with `is` across the churn, on a list (where `is` is defined).
    auto xs2 = xs
    print(id(xs) == id(xs2))
    print(xs is xs2)
    print("ok")
