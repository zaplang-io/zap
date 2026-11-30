# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 5 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: any_box_gc_survive ===
# `Any` boxing + moving-GC soundness (epic #1724, issue #1725).
#
# Box values of several payload shapes into `Any` locals — a tagged-inline
# scalar and `None` (stored inline in `data`, no allocation), and heap-shaped
# `str`/`list` payloads (a heap pointer in `data`). Then churn the GC heap and
# force collections while those `Any` locals are live across the safepoints, and
# use them again afterwards so each is spilled as an aggregate root. The moving
# collector must trace an `Any` value through its `zap_desc_any` descriptor (the
# conditional `ZAP_TD_ANY` walk): skip the inline scalar/None `data` word, and
# trace + relocate the heap `str`/`list` `data` word. A missed or mis-traced
# word would corrupt the heap and crash here.
#
# Unbox (`x as T`) is #1727, so the payloads are not read back; this fixture
# proves the box lowers and runs and that the `Any` GC rooting is sound. Output
# is a fixed sentinel — no heap-byte assertions (non-deterministic across
# collectors).

@dynamic
def keep(Any x) -> Any:
    return x

def churn(int64 n):
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]

def c0_main():
    Any scalar = Any(42)
    Any flag = Any(True)
    Any text = Any("a reasonably long heap-allocated string payload")
    Any items = Any([10, 20, 30, 40, 50])
    Any nothing = Any(None)

    churn(100000)
    gc.collect()
    gc.collect()

    # Keep each `Any` (and its heap payload) live across the collections so the
    # aggregate-root `ZAP_TD_ANY` tracing is exercised, not optimized away.
    auto s2 = keep(scalar)
    auto f2 = keep(flag)
    auto t2 = keep(text)
    auto i2 = keep(items)
    auto n2 = keep(nothing)

    churn(100000)
    gc.collect()

    auto s3 = keep(s2)
    auto t3 = keep(t2)
    auto i3 = keep(i2)
    auto n3 = keep(n2)

    print("ok")

# === case: any_cast_typeerror ===
# A mismatched `x as T` downcast raises the new catchable `TypeError`
# (epic #1724, issue #1727): `TypeError ⊂ Exception` (flat, #1566 family),
# distinct from `ValueError` (Python-sibling semantics). The message names the
# actual and the expected type. This fixture pins that it is caught by
# `except TypeError` and by the base `except Exception`, but NOT by a sibling
# `except ValueError` — which lets it escape to the outer `except TypeError`.
def c1_main():
    Any a = Any(42)

    auto caught = 0
    try:
        str s = a as str
        print(s)
    except TypeError as e:
        caught = 1
        print(e)
    print(caught)

    try:
        str s2 = a as str
        print(s2)
    except Exception:
        print("base caught")

    try:
        try:
            bool b = a as bool
            print(b)
        except ValueError:
            print("value caught (wrong)")
    except TypeError:
        print("type caught (correct)")

# === case: any_dict_str_values_1728 ===
# `dict[str, Any]` — the decoded-JSON-shaped value (epic #1724, issue #1728).
# A string-keyed dict whose values are heterogeneous `Any` boxes: build it,
# read each value back by key, unbox with `x as T`, and measure its length.
# The dict VALUE position admits `Any` (the key stays a concrete `str`); each
# value is a GC-traced boxed `{desc, data}` pair.
def c2_main():
    dict[str, Any] obj = {
        "n": Any(1),
        "label": Any("x"),
        "ok": Any(True),
        "ratio": Any(0.5),
    }
    print(obj["n"] as int64)
    print(obj["label"] as str)
    print(obj["ok"] as bool)
    print(obj["ratio"] as float64)
    print(len(obj))

# === case: any_isinstance ===
# `isinstance(x, T)` on an `Any` receiver (epic #1724, issue #1727): a runtime
# descriptor compare. True for the exact boxed type, false for every other —
# across a scalar, a `str`, and a user struct payload.
struct Point:
    int64 x
    int64 y

def c3_main():
    Any ai = Any(42)
    Any astr = Any("hi")
    Any ap = Any(Point(1, 2))

    print(isinstance(ai, int64))
    print(isinstance(ai, str))
    print(isinstance(ai, bool))
    print(isinstance(astr, str))
    print(isinstance(astr, int64))
    print(isinstance(ap, Point))
    print(isinstance(ap, int64))

# === case: any_tuple_fields_1728 ===
# `tuple` with `Any` fields (epic #1724, issue #1728). Each `Any` field of a
# fixed tuple is a pointer to a heap-boxed `{desc, data}` pair (every
# struct-typed field is a pointer), so building the tuple heap-copies the pair
# into the field and the tuple's precise descriptor traces it. Read each field
# back by index and unbox it; a mixed tuple (an `Any` field beside a concrete
# field) keeps the concrete field unboxed.
def c4_main():
    auto t = (Any(1), Any("two"))
    print(t[0] as int64)
    print(t[1] as str)
    auto u = (Any(3.5), 99)
    print(u[0] as float64)
    print(u[1])

def main():
    print("== case: any_box_gc_survive ==")
    c0_main()
    print("== case: any_cast_typeerror ==")
    c1_main()
    print("== case: any_dict_str_values_1728 ==")
    c2_main()
    print("== case: any_isinstance ==")
    c3_main()
    print("== case: any_tuple_fields_1728 ==")
    c4_main()
