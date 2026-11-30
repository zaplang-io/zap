# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 3 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: arg_eval_order_bounded_method ===
# Golden fixture (zaplang-io/zap#1922): a method called on a bounded generic
# receiver `T: Sink` (static conformance dispatch). Inside `run[T]`, the call
# `s.accept(y=b(), x=a())` evaluates in written order (b, a) and binds by name
# (x=1, y=2). Before the fix the bound method's keyword arguments evaluated in
# parameter order (a, b).
interface Sink:
    def accept(self, int64 x, int64 y) -> int64


struct Rec:
    int64 seq
    def accept(self, int64 x, int64 y) -> int64:
        print(f"x={x} y={y}")
        return x * 10 + y


def a() -> int64:
    print("a")
    return 1


def b() -> int64:
    print("b")
    return 2


def run[T: Sink](T s):
    print(s.accept(y=b(), x=a()))


def c0_main():
    Rec r = Rec(seq=0)
    run(r)

# === case: arg_eval_order_exception ===
# Golden fixture (zaplang-io/zap#1922): when more than one argument can raise,
# the FIRST-WRITTEN argument's exception is the one that propagates, because
# evaluation stops at the first raise in written order. `two(y=boom("y"),
# x=boom("x"))` raises from the written-first `y=` argument. Before the fix the
# parameter-order evaluation raised the `x=` argument's exception instead.
def boom(str tag) -> int64:
    raise ValueError(tag)


def two(int64 x, int64 y):
    print("unreached")


def c1_main():
    try:
        two(y=boom("y-written-first"), x=boom("x-written-second"))
    except ValueError as e:
        print(e)

# === case: arg_eval_order_value_struct_copy ===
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


def c2_main():
    take(first=c, second=reset())
    print(c.n)

def main():
    print("== case: arg_eval_order_bounded_method ==")
    c0_main()
    print("== case: arg_eval_order_exception ==")
    c1_main()
    print("== case: arg_eval_order_value_struct_copy ==")
    c2_main()
