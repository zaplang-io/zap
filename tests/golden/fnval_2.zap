# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 2 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: fnval_generic ===
# Higher-order generics (I#163 x I#161): a generic function whose parameter is a
# function value `fn(T)->U`. Monomorphization specializes both the value types
# and the function-value signature, so `apply` instantiates at (int64,int64) and
# (str,int64). Exercised with a top-level function AND a lambda as the callback.
def apply[T, U](T x, fn(T) -> U f) -> U:
    return f(x)

def double(int64 n) -> int64:
    return n + n

def shout(str s) -> int64:
    return len(s)

def c0_main():
    print(apply[int64, int64](21, double))
    print(apply[int64, int64](10, lambda v: v * 3))
    print(apply[str, int64]("hello", shout))

# === case: fnval_store ===
# Storing function values (I#163): a `fn(int64)->int64` value is kept in a struct
# field and in a `list` element, then invoked after being retrieved. A struct
# field preserves the full function type; a list element is retrieved into a
# `fn(...)`-annotated binding (collection elements are stored as uniform
# reference words, so the annotation re-attaches the call signature).
struct Op:
    fn(int64) -> int64 f
    str name

def inc(int64 x) -> int64:
    return x + 1

def dec(int64 x) -> int64:
    return x - 1

def c1_main():
    Op op = Op(inc, "inc")
    auto g = op.f
    print(op.name, g(41))

    auto ops = [inc, dec]
    fn(int64) -> int64 g0 = ops[0]
    fn(int64) -> int64 g1 = ops[1]
    print(g0(10), g1(10))

def main():
    print("== case: fnval_generic ==")
    c0_main()
    print("== case: fnval_store ==")
    c1_main()
