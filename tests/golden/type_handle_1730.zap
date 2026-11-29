# `type(x)` -> a first-class `Type` handle (epic #1724, issue #1730; ADR
# `decisions/lang/1724-any-type.md` #6). End-to-end behaviour, both GC builds.
#
# Pins: `type(x).name` for each receiver kind (scalar / str / struct / tier-3
# enum, on both `Any` and static receivers); `type(x) == type(y)` true iff the
# receivers have the same type; `isinstance(x, type(y))` consistent with
# `isinstance(x, Y)`; and that the `Any`-receiver and static-receiver paths
# agree (same name, same identity). The sema type rules and the lowered IR are
# pinned host-side by `crates/{sema,ir}/tests/type_handle_1730.rs`.

struct Point:
    int64 x
    int64 y

enum Shape:
    Circle(float64 r)
    Square(float64 s)

def main():
    # `.name` for each kind, via a STATIC receiver.
    print(type(42).name)
    print(type(3.5).name)
    print(type(True).name)
    print(type("hi").name)
    print(type([1, 2, 3]).name)
    print(type(Point(1, 2)).name)
    print(type(Shape.Circle(1.0)).name)

    # `.name` via an `Any` receiver agrees with the static path.
    Any ai = Any(7)
    Any astr = Any("hello")
    Any ap = Any(Point(3, 4))
    print(type(ai).name)
    print(type(astr).name)
    print(type(ap).name)

    # Identity `==` / `!=`: true iff same type.
    print(type(1) == type(2))  # True — both int64
    print(type(1) == type("x"))  # False — int64 vs str
    print(type(1) != type(3.5))  # True — int64 vs float64
    print(type("a") == type("b"))  # True — both str

    # Any-receiver vs static-receiver identity agree (same descriptor).
    print(type(ai) == type(99))  # True — both int64
    print(type(astr) == type("z"))  # True — both str
    print(type(ap) == type(Point(9, 9)))  # True — both Point
    print(type(ap) == type(ai))  # False — Point vs int64

    # A `Type` handle bound to a local, reused.
    Type ti = type(ai)
    print(ti.name)  # int64
    print(ti == type(5))  # True

    # isinstance with a `Type` handle matches the type-name form.
    print(isinstance(ai, type(Any(0))))  # True — int64 vs int64
    print(isinstance(ai, type(astr)))  # False — int64 vs str
    print(isinstance(ai, ti))  # True — int64 vs int64 (handle)
    print(isinstance(ai, int64))  # True — the #1727 type-name form
    print(isinstance(astr, type(ai)))  # False — str vs int64
