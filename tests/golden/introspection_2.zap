# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 2 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: introspection_dir_members ===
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

def c0_main():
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

# === case: introspection_isinstance_enum ===
# static-receiver `isinstance(enumvalue, T)` (#2190): a statically-typed enum
# value's test is decided from its known enum type — true iff `T` is that same
# enum, or an interface the enum conforms to. A tier-1 enum is a bare
# discriminant with no runtime descriptor, so the outcome is folded to a
# compile-time constant (the same `const_bools` channel `issubclass` uses)
# rather than a descriptor compare; a tier-3 enum folds the same way. Prints
# `True`/`False` like the other `isinstance` forms. Each call raises the
# non-fatal ZAP5142 "statically decidable" advisory, suppressed per-site with
# `# noqa` so this fixture pins runtime output without warning noise.
interface Named:
    def tag(self) -> int64

enum Color:
    Red
    Green
    Blue

enum Mood:
    Happy
    Sad

enum Shape:
    Dot
    Box(int64 w)

    def tag(self) -> int64:
        return 1

def c1_main():
    Color c = Color.Green
    print(isinstance(c, Color))  # noqa: ZAP5142
    print(isinstance(c, Mood))  # noqa: ZAP5142
    print(isinstance(c, int64))  # noqa: ZAP5142

    # Tier-3 (data-carrying) enum against its own type and an interface it
    # conforms to.
    Shape s = Shape.Dot
    print(isinstance(s, Shape))  # noqa: ZAP5142
    print(isinstance(s, Named))  # noqa: ZAP5142
    print(isinstance(c, Named))  # noqa: ZAP5142

def main():
    print("== case: introspection_dir_members ==")
    c0_main()
    print("== case: introspection_isinstance_enum ==")
    c1_main()
