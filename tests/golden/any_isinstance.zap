# `isinstance(x, T)` on an `Any` receiver (epic #1724, issue #1727): a runtime
# descriptor compare. True for the exact boxed type, false for every other —
# across a scalar, a `str`, and a user struct payload.
struct Point:
    int64 x
    int64 y

def main():
    Any ai = Any(42)
    Any astr = Any("hi")
    Any ap = Any(Point(1, 2))

    print(isinstance(ai, int64))
    print(isinstance(ai, str))
    print(isinstance(ai, bool))
    print(isinstance(astr, str))
    print(isinstance(astr, int64))
    print(isinstance(ap, Point))
    print(isinstance(ap, int64))
