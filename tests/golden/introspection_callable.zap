# `callable(x) -> bool` (#1383): a compile-time constant — Zap knows statically
# whether a value is callable. True for a free function, a function value
# (`fn(...)->...`, #163/D-0067), a lambda, a constructible struct/enum type, and
# a built-in; False for an ordinary value.
struct Point:
    int64 x

def inc(int64 x) -> int64:
    return x + 1

def main():
    auto g = inc
    print(callable(inc))  # True — named function
    print(callable(g))  # True — function value
    print(callable(lambda x: x))  # True — lambda
    print(callable(Point))  # True — constructible type
    print(callable(len))  # True — built-in
    print(callable(42))  # False — a plain value
    auto s = "hi"
    print(callable(s))  # False — a str value
