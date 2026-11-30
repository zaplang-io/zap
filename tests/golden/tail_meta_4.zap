# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 3 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: soft_contextual_keywords_tier2 ===
# Golden fixture: Tier-2 soft (contextual) keywords (#1412, epic #1413):
# `spawn`, `when`, `do`, `unsafe`, `python`. Each is a keyword only in its own
# statement/clause slot and an ordinary identifier everywhere else. This program
# uses all five as a struct field, a parameter, a named-argument label, an
# attribute read and a plain variable — in the SAME program as the `do:`…`while`,
# `unsafe:`, `spawn <call>` and `when target.*:` statement forms — and runs to a
# deterministic result (the `when` arms print the same, so it is OS-independent;
# the single-producer scope join drains after the barrier).


struct Bag:
    str spawn
    str do
    bool unsafe
    str when
    str python


def tag(str spawn, str python) -> str:
    # `spawn` and `python` as ordinary parameters and expressions.
    return spawn + "/" + python


def deposit(channel[str] ch, str v):
    ch <- v


def c0_main():
    # Named-argument labels + attribute reads that are soft keywords.
    auto b = Bag(spawn="w", do="build", unsafe=False, when="now", python="3.12")
    print(b.spawn)  # w
    print(b.do)  # build
    print(b.unsafe)  # False
    print(b.when)  # now
    print(b.python)  # 3.12
    print(tag(spawn=b.spawn, python=b.python))  # w/3.12

    # `do` KEYWORD form (do-while) with a deterministic counter.
    auto n = 0
    do:
        n = n + 1
    while n < 3
    print(n)  # 3

    # `unsafe` KEYWORD form — an ordinary block body runs normally.
    unsafe:
        print("unsafe-ok")  # unsafe-ok

    # `when` KEYWORD form — both arms print the same, so the output does not
    # depend on the target OS.
    when target.os == .linux:
        print("when-ok")  # when-ok
    else:
        print("when-ok")

    # `spawn` KEYWORD form alongside the `spawn` field/variable; the single
    # worker's result is drained after the scope join, so it is deterministic.
    auto ch = channel[str](1)
    auto spawn = b.spawn
    scope:
        spawn deposit(ch, spawn)
    print(<-ch)  # w

# === case: type_handle_1730 ===
# `type(x)` -> a first-class `Type` handle (epic #1724, issue #1730; ADR
# `decisions/lang/1724-any-type.md` #6). End-to-end behaviour, both GC builds.
#
# Pins: `type(x).name` for each receiver kind (scalar / str / struct / tier-3
# enum, on both `Any` and static receivers); `type(x) == type(y)` true iff the
# receivers have the same type; `isinstance(x, type(y))` consistent with
# `isinstance(x, Y)`; and that the `Any`-receiver and static-receiver paths
# agree (same name, same identity). The sema type rules and the lowered IR are
# pinned host-side by `crates/{sema,ir}/tests/type_handle_1730.rs`.

struct Point:
    int64 x
    int64 y

enum Shape:
    Circle(float64 r)
    Square(float64 s)

def c1_main():
    # `.name` for each kind, via a STATIC receiver.
    print(type(42).name)
    print(type(3.5).name)
    print(type(True).name)
    print(type("hi").name)
    print(type([1, 2, 3]).name)
    print(type(Point(1, 2)).name)
    print(type(Shape.Circle(1.0)).name)

    # `.name` via an `Any` receiver agrees with the static path.
    Any ai = Any(7)
    Any astr = Any("hello")
    Any ap = Any(Point(3, 4))
    print(type(ai).name)
    print(type(astr).name)
    print(type(ap).name)

    # Identity `==` / `!=`: true iff same type.
    print(type(1) == type(2))  # True — both int64
    print(type(1) == type("x"))  # False — int64 vs str
    print(type(1) != type(3.5))  # True — int64 vs float64
    print(type("a") == type("b"))  # True — both str

    # Any-receiver vs static-receiver identity agree (same descriptor).
    print(type(ai) == type(99))  # True — both int64
    print(type(astr) == type("z"))  # True — both str
    print(type(ap) == type(Point(9, 9)))  # True — both Point
    print(type(ap) == type(ai))  # False — Point vs int64

    # A `Type` handle bound to a local, reused.
    Type ti = type(ai)
    print(ti.name)  # int64
    print(ti == type(5))  # True

    # isinstance with a `Type` handle matches the type-name form.
    print(isinstance(ai, type(Any(0))))  # True — int64 vs int64
    print(isinstance(ai, type(astr)))  # False — int64 vs str
    print(isinstance(ai, ti))  # True — int64 vs int64 (handle)
    print(isinstance(ai, int64))  # True — the #1727 type-name form
    print(isinstance(astr, type(ai)))  # False — str vs int64

# === case: type_handle_gc_survive_1730 ===
# `Type` handle + moving-GC soundness (epic #1724, issue #1730).
#
# A `Type` handle is the one-field reference struct `$type { const ZapTypeDesc*
# desc }`: an ordinary heap object whose single field is a STATIC descriptor
# global (out of the GC heap). Hold handles live across heap churn and forced
# collections, then use them afterwards, so each is spilled as a GC root and its
# interior `desc` field is walked by the precise collector's generic descriptor.
# The out-of-heap guard (`zap_is_heap_ptr`) must skip the descriptor word rather
# than trying to relocate it; a mis-trace would corrupt the heap and crash here.
# The handle object itself is an ordinary heap object the collector may move, so
# the root must be rewritten correctly too. Output is a fixed sentinel plus the
# names read back afterwards (descriptor identity is immortal, so the names are
# stable across collections).

def keep(Type t) -> Type:
    return t

def churn(int64 n):
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]

def c2_main():
    Any ai = Any(42)
    Any astr = Any("a reasonably long heap-allocated string payload")
    Type ti = type(ai)
    Type ts = type(astr)
    Type tl = type([1, 2, 3])

    churn(100000)
    gc.collect()
    gc.collect()

    auto ti2 = keep(ti)
    auto ts2 = keep(ts)
    auto tl2 = keep(tl)

    churn(100000)
    gc.collect()

    # The descriptors survived: names and identity are intact.
    print(ti2.name)  # int64
    print(ts2.name)  # str
    print(tl2.name)  # list
    print(ti2 == type(Any(7)))  # True — same int64 descriptor after GC
    print(isinstance(ai, ti2))  # True
    print("ok")

def main():
    print("== case: soft_contextual_keywords_tier2 ==")
    c0_main()
    print("== case: type_handle_1730 ==")
    c1_main()
    print("== case: type_handle_gc_survive_1730 ==")
    c2_main()
