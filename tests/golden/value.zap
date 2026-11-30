# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 3 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: value_struct_abi ===
# Golden fixture: D-0051 physical inline / register / sret calling convention.
# A flat `value struct` is passed and returned BY VALUE (no heap box for the
# pass): small ones (<= 2 machine words) travel in registers, larger ones via the
# `sret` struct-return-pointer convention the backend inserts. The observable
# value semantics are unchanged — a value struct is still copied on pass/return
# and on assignment, so a callee's (or a copy's) mutation never escapes.

# Register-sized: two f64 fields fit in registers.
value struct Vec2:
    f64 x
    f64 y

# sret-sized: four int64 fields (32 bytes) are returned via an sret pointer.
value struct Quad:
    int64 a
    int64 b
    int64 c
    int64 d

def mk_vec(f64 x, f64 y) -> Vec2:
    return Vec2(x=x, y=y)

# Mutates its own by-value copy, then returns it; the caller's argument is
# untouched (pass-by-value).
def bump_vec(Vec2 v) -> Vec2:
    v.x = v.x + 1.0
    return v

def mk_quad(int64 a, int64 b, int64 c, int64 d) -> Quad:
    return Quad(a=a, b=b, c=c, d=d)

def sum_quad(Quad q) -> int64:
    return q.a + q.b + q.c + q.d

def c0_main():
    auto v = mk_vec(3.0, 4.0)
    print(v.x)  # 3.0  (returned in registers)
    print(v.y)  # 4.0
    auto w = bump_vec(v)  # callee bumps its own copy and returns it
    print(w.x)  # 4.0
    print(v.x)  # 3.0  — caller's v unchanged by the by-value pass

    auto q = mk_quad(1, 2, 3, 4)  # returned via sret
    print(sum_quad(q))  # 10
    auto r = q  # value copy (independent instance)
    r.a = 100  # mutate the copy only
    print(sum_quad(q))  # 10   — original unaffected
    print(sum_quad(r))  # 109

# === case: value_struct_autokey ===
# Golden fixture: value structs AUTO-derive Eq + Hash with NO `@derive`
# (D-0139/#808). A value struct is copied on insert and has no identity
# (D-0023/D-0051), so by-value equality is its only coherent meaning; the compiler
# synthesizes Eq+Hash iff every field is hashable. Covers a scalar value struct as
# a dict key + set member (equal keys collide, overwrite, de-dup), the auto-derived
# `==`, a nested value aggregate (a value-struct field, derived recursively), and a
# float field — the `-0.0`/`+0.0` collision inherited from the shared #803 key word.
# (A NaN float-field key is a separate runtime-EH edge, see PR #816; not covered.)
value struct Point:
    int64 x
    int64 y


value struct Inner:
    int64 a


value struct Outer:
    Inner i
    int64 b


value struct FPoint:
    float64 v


def c1_main():
    # Auto-derived Eq/Hash as a dict key — no @derive needed.
    dict[Point, int64] d = {}
    d[Point(x=1, y=2)] = 100
    print(d[Point(x=1, y=2)])  # 100  (equal keys collide)
    d[Point(x=1, y=2)] = 200  # overwrite the same slot
    print(d[Point(x=1, y=2)])  # 200
    print(len(d))  # 1

    # Auto-derived `==`.
    print(Point(x=1, y=2) == Point(x=1, y=2))  # True
    print(Point(x=1, y=2) == Point(x=9, y=9))  # False

    # Set membership de-dups equal value structs.
    set[Point] s = set[Point]()
    s.add(Point(x=3, y=4))
    s.add(Point(x=3, y=4))
    s.add(Point(x=5, y=6))
    print(len(s))  # 2

    # A value aggregate of value aggregates auto-derives recursively.
    dict[Outer, str] od = {}
    od[Outer(i=Inner(a=1), b=2)] = "hi"
    print(od[Outer(i=Inner(a=1), b=2)])  # hi
    print(len(od))  # 1

    # Float field: `-0.0` and `+0.0` collide (canonicalized, #803).
    dict[FPoint, int64] fd = {}
    fd[FPoint(v=0.0)] = 7
    print(fd[FPoint(v=-0.0)])  # 7
    print(len(fd))  # 1

# === case: value_struct_interface ===
# Golden fixture: a `value struct` behind an interface value (I#75 Part 1, D-0051
# + D-0016). An interface value is a `{data, itable}` fat pointer whose `data`
# word must hold a pointer, but a value struct has no stable address, so on the
# concrete -> interface conversion it is BOXED: copied to a fresh heap instance
# that `data` points at. The box is an independent copy (value semantics) and a
# normal GC object (traced under both collectors).
#
# This fixture proves two things:
#   1. Dynamic dispatch works for a boxed value struct, and is dynamic across two
#      value-struct implementors (Rect, Square) at the same call site.
#   2. The boxed copy is independent of the original: mutating the source after
#      the conversion does not change what the interface value sees.

interface Shape:
    def area(self) -> f64
    def name(self) -> str

value struct Rect:
    f64 w
    f64 h

    def area(self) -> f64:
        return self.w * self.h

    def name(self) -> str:
        return "rect"

value struct Square:
    f64 side

    def area(self) -> f64:
        return self.side * self.side

    def name(self) -> str:
        return "square"

# Takes its argument as an interface value (by-value fat pointer over a boxed
# value struct) and dispatches through it — the same body serves every
# implementor.
def describe(Shape s) -> f64:
    print(s.name())
    return s.area()

def c2_main():
    # Boxing independence: `s` holds a heap copy of `r` taken at the conversion.
    auto r = Rect(w=2.0, h=3.0)
    Shape s = r
    r.w = 100.0  # mutate the ORIGINAL after it was boxed behind `s`
    r.h = 100.0
    print(s.area())  # 6.0      — the boxed copy is unaffected
    print(r.area())  # 10000.0  — the original did change
    # Dynamic dispatch through an interface-typed parameter, two implementors.
    print(describe(Rect(w=4.0, h=5.0)))  # rect / 20.0
    print(describe(Square(side=6.0)))  # square / 36.0

def main():
    print("== case: value_struct_abi ==")
    c0_main()
    print("== case: value_struct_autokey ==")
    c1_main()
    print("== case: value_struct_interface ==")
    c2_main()
