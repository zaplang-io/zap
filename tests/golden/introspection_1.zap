# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 2 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: introspection_callable ===
# `callable(x) -> bool` (#1383): a compile-time constant — Zap knows statically
# whether a value is callable. True for a free function, a function value
# (`fn(...)->...`, #163/D-0067), a lambda, a constructible struct/enum type, and
# a built-in; False for an ordinary value.
struct Point:
    int64 x

def inc(int64 x) -> int64:
    return x + 1

def c0_main():
    auto g = inc
    print(callable(inc))  # True — named function
    print(callable(g))  # True — function value
    print(callable(lambda x: x))  # True — lambda
    print(callable(Point))  # True — constructible type
    print(callable(len))  # True — built-in
    print(callable(42))  # False — a plain value
    auto s = "hi"
    print(callable(s))  # False — a str value

# === case: introspection_dir_enumvalue ===
# `dir(enumvalue) -> list[str]` (#2190): an enum *value* now lists the same
# variant names as `dir(EnumType)`, since the member set depends only on the
# enum type, which is known statically. Lowering recovers the enum name from the
# value's ZIR type (a tier-1 scalar's enum id or a tier-3 tagged struct's id) —
# no runtime type recovery. Covers tier-1 (bare discriminant), tier-3
# (data-carrying tagged struct), and an enum carrying methods (variants then
# method names, declaration order). Printed element-by-element so the fixture
# does not depend on `list[str]` repr quoting.
enum Color:
    Red
    Green
    Blue

enum Shape:
    Dot
    Box(int64 w)

enum Dir:
    North
    South

    def flip(self) -> int64:
        return 0

def c1_main():
    # Tier-1 enum value: same list as `dir(Color)`.
    Color c = Color.Green
    list[str] dc = dir(c)
    print(len(dc))
    for name in dc:
        print(name)

    # Tier-3 (data-carrying) enum value: variant names, payload shape irrelevant.
    Shape s = Shape.Dot
    list[str] ds = dir(s)
    print(len(ds))
    for name in ds:
        print(name)

    Shape s2 = Shape.Box(7)
    list[str] ds2 = dir(s2)
    print(len(ds2))
    for name in ds2:
        print(name)

    # Enum carrying a method: variants (declaration order) then method names.
    Dir d = Dir.North
    list[str] dd = dir(d)
    print(len(dd))
    for name in dd:
        print(name)

    # The value form matches the type-name form exactly.
    list[str] dct = dir(Color)
    print(len(dc) == len(dct))

def main():
    print("== case: introspection_callable ==")
    c0_main()
    print("== case: introspection_dir_enumvalue ==")
    c1_main()
