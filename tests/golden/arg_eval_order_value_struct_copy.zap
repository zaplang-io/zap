# Golden fixture (zaplang-io/zap#1922, D-0051): a value struct's copy-on-pass is
# taken at the written position of its argument, even when a later-written
# argument mutates the same binding. `take(int64 second, Counter first)` is
# called `take(first=c, second=reset())`: `first=c` is written first, so the
# copy of the module global `c` is taken while it still holds n=1; only then
# does `second=reset()` reassign `c` to n=999. The copy therefore observes
# n=1. Before the fix, parameter-order evaluation ran `reset()` first and copied
# the already-reassigned value (n=999).
value struct Counter:
    int64 n


Counter c = Counter(n=1)


def reset() -> int64:
    c = Counter(n=999)
    return 0


def take(int64 second, Counter first):
    print(f"first.n={first.n} second={second}")


def main():
    take(first=c, second=reset())
    print(c.n)
