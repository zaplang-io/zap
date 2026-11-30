# `dir(T)` / `dir(structvalue) -> list[str]` (#1383): a compile-time list of a
# struct's data-field names (declaration order) or an enum's variant names
# (declaration order). Needs no `@reflect` and no `Any` — the member set is a
# static property of the type. Printed element-by-element so the fixture does
# not depend on `list[str]` repr quoting.
struct Point:
    int64 x
    int64 y

enum Color:
    Red
    Green
    Blue

def main():
    Point p = Point(1, 2)
    list[str] dv = dir(p)
    print(len(dv))
    for name in dv:
        print(name)

    list[str] dt = dir(Point)
    print(len(dt))

    list[str] de = dir(Color)
    print(len(de))
    for variant in de:
        print(variant)
