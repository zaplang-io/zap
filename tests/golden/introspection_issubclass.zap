# `issubclass(A, B) -> bool` (#1383): a fully static type/type subtype test,
# folded at compile time. True iff A and B are the same type, or B is an
# interface A conforms to — a struct/enum by structural conformance (D-0016), a
# refining interface by its supertype closure (D-0139). Zap has no concrete-type
# inheritance, so distinct structs are never subtypes of one another.
interface Shape:
    def area(self) -> int64

interface Solid: Shape
    def volume(self) -> int64

struct Circle:
    int64 r
    def area(self) -> int64:
        return self.r * self.r

struct Point:
    int64 x
    int64 y

def main():
    print(issubclass(Circle, Shape))  # True  — Circle has area(), conforms
    print(issubclass(Point, Shape))  # False — Point has no area()
    print(issubclass(Circle, Circle))  # True  — identity
    print(issubclass(Solid, Shape))  # True  — Solid refines Shape
    print(issubclass(Shape, Solid))  # False — not the reverse
    print(issubclass(int64, int64))  # True  — scalar identity
    print(issubclass(Point, Circle))  # False — distinct structs, no inheritance
