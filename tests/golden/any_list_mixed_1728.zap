# `Any` as a list element (epic #1724, issue #1728; ADR
# decisions/lang/1724-any-type.md). Build a heterogeneous `list[Any]` of
# scalar / str / float / struct payloads, read it back by index, measure its
# length, and iterate it — unboxing each element at the use site with the
# #1727 surface (`isinstance` + `x as T`). The element is stored as a stable,
# GC-traced boxed `{desc, data}` pair, so read-back reconstitutes an `Any`.
struct Point:
    int64 x
    int64 y

@dynamic
def describe(Any x) -> str:
    if isinstance(x, bool):
        return "bool:" + str(x as bool)
    if isinstance(x, int64):
        return "int:" + str(x as int64)
    if isinstance(x, float64):
        return "float:" + str(x as float64)
    if isinstance(x, str):
        return "str:" + x as str
    if isinstance(x, Point):
        auto p = x as Point
        return "point:" + str(p.x + p.y)
    return "other"

def main():
    list[Any] xs = [Any(1), Any("two"), Any(3.5), Any(True), Any(Point(7, 9))]
    print(len(xs))
    print(describe(xs[0]))
    print(describe(xs[4]))
    for x in xs:
        print(describe(x))
