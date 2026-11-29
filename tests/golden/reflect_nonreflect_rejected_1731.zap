# NEGATIVE (epic #1724, issue #1731): a runtime-name accessor over a struct that
# is NOT marked `@reflect` is a compile error (ZAP4095). Reflection is
# pay-only-where-used, so an ordinary struct carries no runtime field table.
struct Point:
    float64 x
    float64 y

def main():
    Point p = Point(1.0, 2.0)
    str fx = "x"
    print(getattr(p, fx) as float64)
