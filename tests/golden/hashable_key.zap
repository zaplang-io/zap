# Merged golden fixtures (zaplang-io/zap#2206 convention): same-class cases for
# the `Hashable` existential hashed key (#2300) concatenated into one
# compile+link+run cycle. Each case prints a `== case: <stem> ==` banner before
# its own output, so a golden diff still localizes to the exact case. Case
# banners are in sorted stem order (a CI gate); colliding top-level symbols are
# per-case prefixed. All output is order-independent (len, membership booleans,
# and direct key lookups — never a set/dict iteration dump, whose order is
# unspecified).
#
# A `set[Hashable]` / `dict[Hashable, _]` holds keys of DIFFERENT concrete
# hashable types at once, each dispatching hash/equality through its own itable
# (the key trampoline). Two locked forks (ADR
# `decisions/lang/2300-hashable-existential-key.md`):
#   1. bare scalars / str / bytes / tier-1 enums / auto-`Hashable` structs are
#      admissible keys;
#   2. numeric identity mirrors #2179 — `1`, `1.0`, `True` are the SAME key; a
#      cross-kind NON-numeric pair (`int` vs `str`) is distinct.

struct Point:
    int64 x
    int64 y

# === case: cross_type_distinct ===
# A non-numeric cross-kind pair stays distinct: the int `1` and the str "1" are
# two different keys (different itables → the eq trampoline short-circuits).
def c0_main():
    set[Hashable] s = set[Hashable]()
    s.add(1)
    s.add("1")
    print(len(s))  # 2
    print(1 in s)  # True
    print("1" in s)  # True

# === case: dict_hetero ===
# `dict[Hashable, str]` keyed heterogeneously: insert, lookup, membership and
# delete across int / str / float keys.
def c1_main():
    dict[Hashable, str] d = dict[Hashable, str]()
    d[1] = "one"
    d["a"] = "ay"
    d[2.5] = "two-five"
    print(len(d))  # 3
    print(d[1])  # one
    print(d["a"])  # ay
    print(d[2.5])  # two-five
    print("a" in d)  # True
    print(99 in d)  # False
    del d[1]
    print(1 in d)  # False
    print(len(d))  # 2

# === case: gc_stress ===
# Volume of heterogeneous boxed keys (each `.add` allocates a `$hashbox` + a fat
# cell) to exercise moving-GC tracing of the key cells. Order-independent and
# with NO exact heap-byte assertions (GC triggers are non-deterministic): only
# len and membership/lookup, which must survive collection.
def c2_main():
    set[Hashable] s = set[Hashable]()
    for i in range(0, 300):
        s.add(i)
        s.add(str(i))
    print(len(s))  # 600
    print(150 in s)  # True
    print("150" in s)  # True
    print(300 in s)  # False
    dict[Hashable, int64] d = dict[Hashable, int64]()
    for i in range(0, 300):
        d[i] = i
        d[str(i)] = i * 2
    print(len(d))  # 600
    print(d[150])  # 150
    print(d["150"])  # 300

# === case: hetero_basic ===
# A heterogeneous set holds an int, a str and a float at once; membership
# dispatches to the right key's hash/eq.
def c3_main():
    set[Hashable] s = set[Hashable]()
    s.add(1)
    s.add("a")
    s.add(3.5)
    print(len(s))  # 3
    print(1 in s)  # True
    print("a" in s)  # True
    print(3.5 in s)  # True
    print(2 in s)  # False
    print("z" in s)  # False

# === case: numeric_identity ===
# Fork 2: `1` (int), `1.0` (float) and `True` (bool) are one key; a later
# numeric write overwrites the same dict slot (CPython parity).
def c4_main():
    set[Hashable] s = set[Hashable]()
    s.add(1)
    s.add(1.0)
    s.add(True)
    print(len(s))  # 1
    print(1 in s)  # True
    print(1.0 in s)  # True
    print(True in s)  # True
    print(0 in s)  # False
    dict[Hashable, int64] d = dict[Hashable, int64]()
    d[1] = 10
    d[1.0] = 20
    d[True] = 30
    print(len(d))  # 1
    print(d[1])  # 30
    print(d[1.0])  # 30

# === case: struct_keys ===
# An auto-`Hashable` value struct sits in the same set as a scalar: the struct
# dedups by value (its own `__hash__`/`__eq__`), and a struct key and a scalar
# key never collide (distinct itables).
def c5_main():
    set[Hashable] s = set[Hashable]()
    s.add(Point(1, 2))
    s.add(Point(1, 2))
    s.add(7)
    print(len(s))  # 2
    print(7 in s)  # True
    print(Point(1, 2) in s)  # True
    print(Point(3, 4) in s)  # False

def main():
    print("== case: cross_type_distinct ==")
    c0_main()
    print("== case: dict_hetero ==")
    c1_main()
    print("== case: gc_stress ==")
    c2_main()
    print("== case: hetero_basic ==")
    c3_main()
    print("== case: numeric_identity ==")
    c4_main()
    print("== case: struct_keys ==")
    c5_main()
