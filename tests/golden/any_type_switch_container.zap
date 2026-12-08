# `Any` type-switch over `Any`-in-a-container elements (issue #2158, building on
# #1728; ADR decisions/lang/2158-any-type-switch.md). A heterogeneous
# `list[Any]` is iterated and each element is type-switched at the use site —
# the element reads back as an `Any` (a stable boxed `{desc, data}` pair, #1728),
# so the same descriptor dispatch that works on a bare `Any` argument works on a
# container element. Also nests: an `Any` holding a `list[Any]` is matched to
# `list` and then its elements are type-switched in turn.
struct Point:
    int64 x
    int64 y

@dynamic
def tag(Any x) -> str:
    match x:
        case int64 n:
            return "i" + str(n)
        case str s:
            return "s:" + s
        case Point p:
            return "pt:" + str(p.x + p.y)
        case list[Any] inner:
            str acc = "["
            for e in inner:
                acc = acc + tag(e) + " "
            return acc + "]"
        case _:
            return "?"

def main():
    list[Any] xs = [Any(1), Any("two"), Any(Point(3, 4))]
    for x in xs:
        print(tag(x))
    Any nested = Any([Any(10), Any(20)])
    print(tag(nested))
