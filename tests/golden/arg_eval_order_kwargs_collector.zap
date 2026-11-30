# Golden fixture (zaplang-io/zap#1922): a `**`-collector parameter (#601). The
# explicit fixed argument and the collected keywords all evaluate in written
# order: `h(y=c(), q=b(), x=a())` prints c, b, a. The collected values are
# summed (order-independent, so this does not depend on dict iteration order):
# x=1, plus y=3 and q=2 -> 6. Before the fix the collector's keywords evaluated
# in parameter order, after the fixed argument (a, then c, b).
def a() -> int64:
    print("a")
    return 1


def b() -> int64:
    print("b")
    return 2


def c() -> int64:
    print("c")
    return 3


def h(int64 x, int64 **rest) -> int64:
    auto total = x
    for k in rest.keys():
        total = total + rest[k]
    return total


def main():
    print(h(y=c(), q=b(), x=a()))
