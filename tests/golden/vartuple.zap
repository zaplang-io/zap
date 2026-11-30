# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 5 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: vartuple_basics ===
# Golden fixture: variadic tuple[T] Phase 1 (#1473) — the type, tuple(iterable)
# construction, indexing, iteration, len, and the Python-parens repr. Equality,
# hashing, ordering, concat and slicing are later phases (#1474/#1475).
def c0_main():
    # construct from an iterable
    auto t = tuple([10, 20, 30])
    print(t)  # (10, 20, 30)
    print(len(t))  # 3
    print(t[0])  # 10
    print(t[2])  # 30
    print(t[-1])  # 30  (negative index, like a list)

    # iterate
    int64 s = 0
    for x in t:
        s = s + x
    print(s)  # 60

    # from range / str
    print(tuple(range(3)))  # (0, 1, 2)
    print(tuple("ab"))  # ('a', 'b')

    # single-element (trailing comma) and empty
    print(tuple([7]))  # (7,)
    tuple[int64] e = tuple[int64]()
    print(e)  # ()
    print(len(e))  # 0

    # typed construction + annotation round-trip
    tuple[int64] ti = tuple[int64]([1, 2])
    print(ti)  # (1, 2)
    tuple[int64] ann = tuple([5, 6])
    print(ann[1])  # 6

# === case: vartuple_eq ===
# Golden fixture: variadic tuple[T] equality (#1474, Phase 2 part 1). Element-
# wise `==` / `!=` over the frozen buffer: equal length + equal elements. Hashing
# / dict-set-key use is the remaining part of #1474 (needs the key-representation
# change). Ordering/concat/slicing are #1475.
def c1_main():
    auto a = tuple([1, 2, 3])
    auto b = tuple([1, 2, 3])
    auto c = tuple([1, 2])
    auto d = tuple([1, 2, 4])
    print(a == b)  # True
    print(a == c)  # False  (different length)
    print(a == d)  # False  (different element)
    print(a != b)  # False
    print(a != c)  # True

    # str elements (compared by value, not pointer identity)
    auto s1 = tuple(["x", "y"])
    auto s2 = tuple(["x", "y"])
    auto s3 = tuple(["x", "z"])
    print(s1 == s2)  # True
    print(s1 == s3)  # False

    # two independently-built empty tuples are equal
    print(tuple[int64]() == tuple[int64]())  # True

# === case: vartuple_key ===
# Golden fixture: variadic tuple[T] as a dict key / set member (#1474, hashing).
# A tuple[T] hashes by content (fold of element hashes) and compares by value, so
# a same-content tuple built separately hits the same entry. Only fixed labels /
# lengths / booleans are printed (dict/set order is unspecified, #1066).
def c2_main():
    # --- dict with tuple[int64] keys ---
    dict[tuple[int64], str] d = dict[tuple[int64], str]()
    d[tuple([1, 2])] = "a"
    d[tuple([3, 4])] = "b"
    print(d[tuple([1, 2])])  # a   (same-content key, different object)
    print(len(d))  # 2
    print(tuple([1, 2]) in d)  # True
    print(tuple([9, 9]) in d)  # False

    # --- set of tuples: dedup by content ---
    auto s = set([tuple([1, 2]), tuple([3, 4]), tuple([1, 2])])
    print(len(s))  # 2
    print(tuple([3, 4]) in s)  # True
    print(tuple([5, 6]) in s)  # False

    # --- str-element tuple key ---
    dict[tuple[str], int64] m = dict[tuple[str], int64]()
    m[tuple(["x", "y"])] = 7
    print(m[tuple(["x", "y"])])  # 7

# === case: vartuple_kinds ===
# Golden fixture: variadic tuple[T] element-kind coverage (#1476) — enum and
# bytes elements, a tuple[T] nested inside a list (read-back recovers the precise
# tuple type and renders it `(…)`), and an enum-element tuple as a set member.
enum Color:
    RED
    GREEN
    BLUE


def c3_main():
    # enum-element tuple
    auto e = tuple([Color.RED, Color.BLUE])
    print(e)  # (Color.RED, Color.BLUE)
    print(e[1])  # Color.BLUE
    print(e == tuple([Color.RED, Color.BLUE]))  # True

    # bytes-element tuple (elements compared by content)
    auto b = tuple([bytes("hi"), bytes("yo")])
    print(b)  # (b'hi', b'yo')
    print(b == tuple([bytes("hi"), bytes("yo")]))  # True

    # a tuple[T] nested in a list: the whole-container repr recurses into each
    # Elem::VarTuple element (#1516), and indexing reads back the precise
    # tuple[int64].
    auto nested = [tuple([1, 2]), tuple([3, 4])]
    print(nested)  # [(1, 2), (3, 4)]
    print(nested[0])  # (1, 2)
    print(nested[1][1])  # 4

    # enum-element tuple as a set member (dedup by content)
    auto s = set([tuple([Color.RED]), tuple([Color.BLUE]), tuple([Color.RED])])
    print(len(s))  # 2

# === case: vartuple_ops ===
# Golden fixture: variadic tuple[T] ordering, concatenation, slicing (#1475).
# Ordering is lexicographic (shorter-is-less on a common prefix); `+` concatenates
# into a fresh tuple; a slice is a fresh tuple[T].
def c4_main():
    auto a = tuple([1, 2, 3])
    auto b = tuple([1, 2, 4])
    auto c = tuple([1, 2])

    # lexicographic ordering
    print(a < b)  # True   (3 < 4 at index 2)
    print(b < a)  # False
    print(c < a)  # True   (shorter prefix is less)
    print(a <= a)  # True
    print(a > c)  # True
    print(a >= b)  # False

    # concatenation
    auto cat = a + c
    print(cat)  # (1, 2, 3, 1, 2)
    print(len(cat))  # 5

    # slicing -> tuple[T]
    auto t = tuple([10, 20, 30, 40, 50])
    print(t[1:4])  # (20, 30, 40)
    print(t[:2])  # (10, 20)
    print(t[3:])  # (40, 50)
    print(t[::2])  # (10, 30, 50)
    print(t[::-1])  # (50, 40, 30, 20, 10)

    # str-element ordering
    print(tuple(["a", "b"]) < tuple(["a", "c"]))  # True

def main():
    print("== case: vartuple_basics ==")
    c0_main()
    print("== case: vartuple_eq ==")
    c1_main()
    print("== case: vartuple_key ==")
    c2_main()
    print("== case: vartuple_kinds ==")
    c3_main()
    print("== case: vartuple_ops ==")
    c4_main()
