# NEGATIVE (epic #1724, issue #1732): `vars` over a struct that is NOT marked
# `@reflect` is a compile error (ZAP4095). Reflection is pay-only-where-used, so
# an ordinary struct exposes no runtime field snapshot.
struct Point:
    float64 x
    float64 y

def main():
    dict[str, Any] d = vars(Point(1.0, 2.0))
    print(len(d))
