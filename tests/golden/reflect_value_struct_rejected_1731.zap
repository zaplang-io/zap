# NEGATIVE (epic #1724, issue #1731): `@reflect` is not allowed on a
# `value struct` (ZAP4095) — a value struct is copied when received, so a
# runtime-name `setattr` would mutate a throwaway copy.
@reflect
value struct Point:
    float64 x
    float64 y

def main():
    Point p = Point(1.0, 2.0)
    print(hasattr(p, "x"))
