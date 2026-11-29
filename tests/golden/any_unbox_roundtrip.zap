# `Any` unbox round-trip (epic #1724, issue #1727). Box a value of every
# supported payload shape into an `Any` (a tagged-inline scalar, a heap `str`,
# a heap `list`, a user struct) and downcast it back with `x as T`. Each
# descriptor matches, so no `TypeError` is raised and every value round-trips
# exactly. Comparing the unboxed values back to the originals keeps the fixture
# independent of per-type print formatting; the sentinel is the only output.
struct Point:
    int64 x
    int64 y

def main():
    Any ai = Any(42)
    Any ab = Any(True)
    Any af = Any(2.5)
    Any ac = Any(chr(122))
    Any astr = Any("hello")
    Any al = Any([10, 20, 30])
    Any ap = Any(Point(7, 9))

    int64 i = ai as int64
    bool b = ab as bool
    float64 f = af as float64
    char c = ac as char
    str s = astr as str
    list[int64] xs = al as list[int64]
    Point p = ap as Point

    bool ok = i == 42 and b and f == 2.5 and c == chr(122) and s == "hello" and xs[0] == 10 and xs[2] == 30 and len(xs) == 3 and p.x == 7 and p.y == 9
    if ok:
        print("roundtrip ok")
    else:
        print("roundtrip FAILED")
