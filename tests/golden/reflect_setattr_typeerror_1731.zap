# A `setattr` whose `Any` value's type does not match the field raises a
# catchable `TypeError` (#1727) — distinct from the `AttributeError` a missing
# field raises (#1731). The failed store leaves the field unchanged.
@reflect
struct Point:
    float64 x
    float64 y

def main():
    Point p = Point(1.0, 2.0)

    try:
        setattr(p, "x", Any("not a float"))
        print("unreachable")
    except TypeError as e:
        print(e)

    # Also catchable as the base `Exception` (int64 into a float64 field).
    try:
        setattr(p, "y", Any(7))
        print("unreachable")
    except Exception:
        print("base caught")

    # The mismatched stores did not mutate the fields.
    print(getattr(p, "x") as float64)
    print(getattr(p, "y") as float64)
