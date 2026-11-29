# NEGATIVE (epic #1724, issue #1731): `delattr` is never supported — Zap struct
# layouts are fixed, so a field cannot be removed at run time (ZAP4095).
@reflect
struct Point:
    float64 x
    float64 y

def main():
    Point p = Point(1.0, 2.0)
    delattr(p, "x")
