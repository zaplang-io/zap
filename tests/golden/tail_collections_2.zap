# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: oset ===
# Golden fixture: insertion-ordered set as a generic collection type (#983).
#
# oset preserves first-insertion order (unlike the built-in hash `set`): get(i)
# visits elements in the order they were first added, duplicates are ignored,
# and contains is O(1). `oset[int64]()` is the generic constructor; the old
# int64-only `oset.new()` module API is gone (D-0208).
def c0_main():
    auto s = oset[int64]()
    s.add(10)
    s.add(20)
    s.add(10)
    s.add(30)
    print(len(s))
    print(s.get(0))
    print(s.get(1))
    print(s.get(2))
    if s.contains(20):
        print(1)
    else:
        print(0)
    if s.contains(99):
        print(1)
    else:
        print(0)

# === case: oset_str ===
# Golden fixture: an insertion-ordered set of strings (#983).
#
# `oset[str]` is a `Hashable`-element ordered set: membership is O(1) via the
# backing hash set (str keys hashed by content), iteration follows first-add
# order, and duplicates are ignored. Also exercises the `oset[T](iterable)`
# constructor and `x in s` membership.
def c1_main():
    auto s = oset[str]()
    s.add("foo")
    s.add("bar")
    s.add("foo")
    s.add("baz")
    print(len(s))
    for x in s:
        print(x)
    if "bar" in s:
        print(1)
    else:
        print(0)
    if "qux" in s:
        print(1)
    else:
        print(0)
    print(s.get(0))
    # constructor from an iterable: dedup, keep first-seen order
    auto t = oset[str](["a", "b", "a", "c"])
    print(len(t))
    for y in t:
        print(y)

# === case: range_iter ===
# Golden fixture: a user-defined iterable driven by `for` (iteration protocol,
# D-0048). `Range.__iter__` yields a fresh comma-ok iterator each time, so the
# same `Range` can be iterated twice; each loop sums 0..4 = 10, total 20.
struct Range:
    int64 lo
    int64 hi
    def __iter__(self) -> RangeIter:
        return RangeIter(cur=self.lo, hi=self.hi)

struct RangeIter:
    int64 cur
    int64 hi
    def __iter__(self) -> RangeIter:
        return self
    def __next__(self) -> (int64, bool):
        if self.cur >= self.hi:
            return (0, False)
        auto v = self.cur
        self.cur = self.cur + 1
        return (v, True)

def c2_main():
    auto r = Range(lo=0, hi=5)
    auto a = 0
    for x in r:
        a = a + x
    auto b = 0
    for x in r:
        b = b + x
    print(a + b)

# === case: tuple_set_elem ===
# Golden fixture: tuples as set elements (#680, D-0049). Set elements are hashed
# and compared exactly like dict keys, so a tuple element uses the same
# synthesized structural `__hash__`/`__eq__`. Exercises literal construction
# with duplicates (dedup by structural equality), `len`, membership (`in`,
# present and absent), `.add` (new and already-present), and nested tuples.
def c3_main():
    # Literal with a structural duplicate -> deduplicated.
    auto s = {(1, 2), (3, 4), (1, 2)}
    print(len(s))  # 2
    if (1, 2) in s:
        print(1)  # 1
    else:
        print(0)
    if (5, 6) in s:
        print(1)
    else:
        print(0)  # 0
    s.add((5, 6))  # new element
    s.add((1, 2))  # already present -> no-op
    print(len(s))  # 3
    if (5, 6) in s:
        print(1)  # 1
    else:
        print(0)

    # (int, str) tuple elements: str compared by value.
    auto ss = {(1, "x"), (2, "y"), (1, "x")}
    print(len(ss))  # 2
    if (2, "y") in ss:
        print(1)  # 1
    else:
        print(0)
    if (2, "z") in ss:
        print(1)
    else:
        print(0)  # 0

    # Nested tuple elements.
    auto sn = {((1, 2), 3), ((1, 2), 3), ((1, 2), 4)}
    print(len(sn))  # 2
    if ((1, 2), 4) in sn:
        print(1)  # 1
    else:
        print(0)
    if ((1, 2), 5) in sn:
        print(1)
    else:
        print(0)  # 0

def main():
    print("== case: oset ==")
    c0_main()
    print("== case: oset_str ==")
    c1_main()
    print("== case: range_iter ==")
    c2_main()
    print("== case: tuple_set_elem ==")
    c3_main()
