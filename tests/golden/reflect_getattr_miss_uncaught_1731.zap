# An *uncaught* `AttributeError` from a runtime-name `getattr` miss (epic #1724,
# issue #1731) terminates the process non-zero with the missing-attribute
# diagnostic, unwinding through the top-level handler (`zap_uncaught`). Buffered
# stdout ("reached") is flushed on exit.
@reflect
struct Point:
    float64 x
    float64 y

def main() -> int64:
    Point p = Point(1.0, 2.0)
    print("reached")
    Any v = getattr(p, "z")
    print(v as float64)
    return 0
