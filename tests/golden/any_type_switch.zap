# `Any` type-switch — dispatch + bind over every payload kind (epic #1724,
# issue #2158; ADR decisions/lang/2158-any-type-switch.md). A `match` over an
# `Any` scrutinee with `case T b:` arms reaches the arm whose type the `Any`
# actually holds and binds the unboxed value, exactly as the equivalent
# `isinstance` / `x as T` chain (#1727) would — sugar, no new runtime. The
# dispatch is a runtime descriptor compare, so each of a scalar, a str, a
# struct and a tier-3 enum value selects its own arm. Each arm compares the
# bound value back to the original to keep the fixture independent of per-type
# print formatting; `describe` returns a tag + the checked value.
struct Circle:
    int64 r

enum Shape:
    Dot
    Seg(int64 len)

@dynamic
def describe(Any x) -> str:
    match x:
        case int64 n:
            return "int:" + str(n + 1)
        case float64 f:
            if f == 2.5:
                return "float:2.5"
            return "float:other"
        case bool b:
            if b:
                return "bool:yes"
            return "bool:no"
        case char c:
            if c == chr(90):
                return "char:Z"
            return "char:other"
        case str s:
            return "str:" + s
        case Circle cir:
            return "circle:" + str(cir.r)
        case Shape sh:
            return "shape"
        case _:
            return "other"

def main():
    print(describe(Any(41)))
    print(describe(Any(2.5)))
    print(describe(Any(True)))
    print(describe(Any(chr(90))))
    print(describe(Any("hello")))
    print(describe(Any(Circle(7))))
    print(describe(Any(Shape.Dot)))
    print(describe(Any([1, 2, 3])))
