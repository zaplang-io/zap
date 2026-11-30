# Golden fixture (zaplang-io/zap#1922): a reordered argument value stays rooted
# for the precise GC while a later-written argument allocates. `use(str b,
# str a)` is called `use(a=tag(), b=churn())`: the written-first `a=tag()`
# produces a heap string that is bound to the LATER parameter, and must survive
# the heavy allocation `churn()` performs while it is held. The printed `a`
# proves the reordered value was not collected.
def tag() -> str:
    return "kept-" + str(len([1, 2, 3]))


def churn() -> str:
    list[int64] acc = []
    int64 i = 0
    while i < 50000:
        acc.append(i)
        i = i + 1
    return "churned-" + str(len(acc))


def use(str b, str a):
    print(a)
    print(b)


def main():
    use(a=tag(), b=churn())
