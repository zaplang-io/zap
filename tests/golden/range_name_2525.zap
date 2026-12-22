# Golden fixture: `range` is an ordinary name (#2525). A type declares and
# calls `range()`, an interface requires it, `range` works as a field,
# parameter, keyword label, pattern label and module alias, and the built-in
# `range(...)`, the `range` type and the `@range(...)` field decorator keep
# working in the same program.
import math as range


interface Spanned:
    def range(self) -> int64


struct Window:
    @range(min=0, max=100)
    int64 width
    int64 range = 0


struct Ruler:
    int64 length

    def range(self) -> int64:
        return self.length * 2


def widen(int64 lo, int64 range = 3) -> int64:
    return lo + range


def describe(Spanned s) -> int64:
    return s.range()


def main():
    auto w = Window(width=7, range=2)
    print(w.range)  # 2
    auto ruler = Ruler(length=5)
    print(ruler.range())  # 10
    print(describe(ruler))  # 10
    print(widen(1))  # 4
    print(widen(1, range=5))  # 6

    range r = range(1, 10, 3)
    print(len(r))  # 3
    int64 total = 0
    for i in range(4):
        total += i
    print(total)  # 6
    print(range.gcd(12, 18))  # 6

    match w:
        case Window(range=2):
            print("matched range=2")
        case _:
            print("other")

    try:
        auto bad = Window(width=500)
        print(bad.width)
    except ValueError:
        print("width out of range")
