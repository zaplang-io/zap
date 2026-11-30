# static-receiver `isinstance(x, Iface)` against an INTERFACE target (#2189):
# whether the receiver's statically-known type conforms to the interface is
# decided at compile time (structural conformance / refining-supertype closure,
# D-0016/D-0139) and folded to a constant `bool` — the same checker→lowering
# channel `issubclass` uses. It prints `True`/`False` and raises the non-fatal
# ZAP5142 "statically decidable" advisory, suppressed per-site with `# noqa` so
# this fixture pins runtime output without warning noise.
interface Drawable:
    def area(self) -> int64

interface Solid: Drawable
    def volume(self) -> int64

struct Circle:
    int64 r
    def area(self) -> int64:
        return self.r * self.r

struct Ball:
    int64 r
    def area(self) -> int64:
        return self.r

    def volume(self) -> int64:
        return self.r * self.r * self.r

struct Point:
    int64 x
    int64 y

enum Region:
    Empty
    Rect(int64 w)
    def area(self) -> int64:
        return 0

def main():
    Circle c = Circle(2)
    Ball b = Ball(3)
    Point p = Point(1, 1)
    Region reg = Region.Empty
    print(isinstance(c, Drawable))  # noqa: ZAP5142
    print(isinstance(p, Drawable))  # noqa: ZAP5142
    print(isinstance(b, Solid))  # noqa: ZAP5142
    print(isinstance(c, Solid))  # noqa: ZAP5142
    print(isinstance(reg, Drawable))  # noqa: ZAP5142
