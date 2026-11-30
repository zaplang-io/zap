# `dir(...)` member listing (#2188): the member-name list now also includes
# methods, and an interface type name lists its required methods. The order is
# data members first (declaration order) then methods (declaration order); an
# interface lists its own methods then its refined-supertype closure,
# de-duplicated (D-0139). Printed element-by-element so the fixture does not
# depend on `list[str]` repr quoting.
struct Point:
    int64 x
    int64 y
    def norm(self) -> int64:
        return self.x * self.x + self.y * self.y

    def scaled(self, int64 k) -> int64:
        return self.x * k

enum Shape3:
    Dot
    Box(int64 w)
    def kind(self) -> int64:
        return 1

interface Drawable:
    def area(self) -> int64

interface Solid: Drawable
    def volume(self) -> int64

def main():
    list[str] ds = dir(Point)
    print(len(ds))
    for name in ds:
        print(name)

    print("--")
    list[str] de = dir(Shape3)
    for name in de:
        print(name)

    print("--")
    list[str] di = dir(Solid)
    for name in di:
        print(name)
