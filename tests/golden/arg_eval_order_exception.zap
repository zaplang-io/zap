# Golden fixture (zaplang-io/zap#1922): when more than one argument can raise,
# the FIRST-WRITTEN argument's exception is the one that propagates, because
# evaluation stops at the first raise in written order. `two(y=boom("y"),
# x=boom("x"))` raises from the written-first `y=` argument. Before the fix the
# parameter-order evaluation raised the `x=` argument's exception instead.
def boom(str tag) -> int64:
    raise ValueError(tag)


def two(int64 x, int64 y):
    print("unreached")


def main():
    try:
        two(y=boom("y-written-first"), x=boom("x-written-second"))
    except ValueError as e:
        print(e)
