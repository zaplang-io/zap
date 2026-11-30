# `dir(enumvalue) -> list[str]` (#2190): an enum *value* now lists the same
# variant names as `dir(EnumType)`, since the member set depends only on the
# enum type, which is known statically. Lowering recovers the enum name from the
# value's ZIR type (a tier-1 scalar's enum id or a tier-3 tagged struct's id) —
# no runtime type recovery. Covers tier-1 (bare discriminant), tier-3
# (data-carrying tagged struct), and an enum carrying methods (variants then
# method names, declaration order). Printed element-by-element so the fixture
# does not depend on `list[str]` repr quoting.
enum Color:
    Red
    Green
    Blue

enum Shape:
    Dot
    Box(int64 w)

enum Dir:
    North
    South

    def flip(self) -> int64:
        return 0

def main():
    # Tier-1 enum value: same list as `dir(Color)`.
    Color c = Color.Green
    list[str] dc = dir(c)
    print(len(dc))
    for name in dc:
        print(name)

    # Tier-3 (data-carrying) enum value: variant names, payload shape irrelevant.
    Shape s = Shape.Dot
    list[str] ds = dir(s)
    print(len(ds))
    for name in ds:
        print(name)

    Shape s2 = Shape.Box(7)
    list[str] ds2 = dir(s2)
    print(len(ds2))
    for name in ds2:
        print(name)

    # Enum carrying a method: variants (declaration order) then method names.
    Dir d = Dir.North
    list[str] dd = dir(d)
    print(len(dd))
    for name in dd:
        print(name)

    # The value form matches the type-name form exactly.
    list[str] dct = dir(Color)
    print(len(dc) == len(dct))
