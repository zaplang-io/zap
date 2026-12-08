# Golden fixture: `bisect` over an ordered `value struct` (zaplang-io/zap#2339).
# An element type that provides a three-way `__cmp__` — via `@derive(Ord)` or
# hand-written (D-0047) — is now searchable/insertable with `bisect`, dispatching
# to that `__cmp__` like the `< <= > >=` operators, `sort`/`min`/`max` (#2329),
# and CPython's `bisect`. Before #2339 the bisect lowering word-compared the raw
# element and rejected every struct at lowering.
#
# This proves the RUNTIME ordering (a `zap ir` dump proves only that it lowers):
# every call prints its insertion point / the resulting list, so a regression in
# the comparator bisect shows as a stdout diff. Covered: `bisect_left` /
# `bisect_right` over a `@derive(Ord)` struct (lexicographic `(x, y)` order, both
# keys), `insort_left` / `insort_right` keeping the list sorted, and left-vs-right
# placement among equal elements via a hand-written `__cmp__`. Negative cases (an
# unordered value struct errors with an actionable "@derive(Ord)" message) are
# host lowering/sema tests in `crates/ir/tests/bisect_ord_dispatch_2339.rs` and
# the `zapc_sema` lib tests.

import bisect


@derive(Ord)
value struct Pt:
    int64 x
    int64 y


# A hand-written three-way `__cmp__` orders by `cents` — the comparator path is
# not special to `@derive`.
value struct Money:
    int64 cents

    def __cmp__(self, Money other) -> int64:
        if self.cents < other.cents:
            return -1
        if self.cents > other.cents:
            return 1
        return 0


def pts(list[Pt] xs) -> str:
    auto out = ""
    for p in xs:
        out = out + "(" + str(p.x) + "," + str(p.y) + ")"
    return out


def cents(list[Money] xs) -> str:
    auto out = ""
    auto first = True
    for m in xs:
        if first:
            out = out + str(m.cents)
            first = False
        else:
            out = out + "," + str(m.cents)
    return out


def bounds():
    auto a = [1, 3, 3, 5, 7]
    assert bisect.bisect_left(a, 3, 2) == 2
    assert bisect.bisect_right(a, 3, 0, 2) == 2
    assert bisect.bisect_left(a, 100, hi=3) == 3
    assert bisect.bisect_left(a, 1, lo=4, hi=2) == 4
    assert bisect.bisect(a=a, x=3, hi=None) == 3
    assert bisect.bisect_right(a, 0, hi=6) == 0
    assert bisect.bisect_left(a, 7, hi=0) == 0
    try:
        bisect.bisect_left(a, 3, lo=-1)
        assert False
    except ValueError:
        pass
    try:
        bisect.insort(a, 3, hi=99)
        assert False
    except IndexError:
        assert len(a) == 5
    auto b = [1, 3, 5, 7]
    bisect.insort(b, 0, 2)
    assert b[2] == 0
    bisect.insort_right(b, 9, 0, 2)
    assert b[2] == 9
    bisect.insort_left(b, 10, lo=9223372036854775807, hi=2)
    assert b[6] == 10
    list[int64] empty = []
    assert bisect.bisect(empty, 1) == 0
    bisect.insort(empty, 1, lo=10)
    assert empty[0] == 1


enum Plain:
    Low
    High


enum Reverse:
    Low
    High

    def __cmp__(self, Reverse other) -> int64:
        if self == other:
            return 0
        if self == Reverse.High:
            return -1
        return 1


def check_equal[T: Comparable](list[T] xs, T x, int64 left, int64 right):
    assert bisect.bisect_left(xs, x) == left
    assert bisect.bisect_right(xs, x) == right
    bisect.insort_left(xs, x)
    bisect.insort_right(xs, x)
    assert bisect.bisect_left(xs, x) == left
    assert bisect.bisect_right(xs, x) == right + 2


def ordered_elements():
    auto bs = [b"a", b"a\x00b", b"a\x00c"]
    assert bisect.bisect_left(bs, b"a\x00b") == 1
    assert bisect.bisect_right(bs, b"a\x00b") == 2
    check_equal(bs, b"a\x00b", 1, 2)
    auto flags = [False, True, True]
    assert bisect.bisect_right(flags, True) == 3
    check_equal(flags, True, 1, 3)
    auto discriminants = [Plain.Low, Plain.High]
    assert bisect.bisect_left(discriminants, Plain.High) == 1
    check_equal(discriminants, Plain.High, 1, 2)
    auto overrides = [Reverse.High, Reverse.High, Reverse.Low]
    assert bisect.bisect_right(overrides, Reverse.High) == 2
    check_equal(overrides, Reverse.High, 0, 2)
    auto pairs = [(1, ("a", 2)), (1, ("a", 3)), (1, ("b", 0))]
    assert bisect.bisect_left(pairs, (1, ("a", 3))) == 1
    assert bisect.bisect_right(pairs, (1, ("a", 3))) == 2
    check_equal(pairs, (1, ("a", 3)), 1, 2)
    assert (1, ("a", 2)) < (1, ("a", 3))


value struct Word:
    str text


def word_length(Word word) -> int64:
    return len(word.text)


def checked_length(Word word) -> int64:
    if word.text == "broken":
        raise ValueError("bad word")
    return len(word.text)


def projections():
    list[Word] words = [Word(text="a"), Word(text="bbb"), Word(text="ccc")]
    assert bisect.bisect_left(words, 3, key=word_length) == 1
    assert bisect.bisect_right(key=lambda item: len(item.text), a=words, x=3) == 3
    auto offset = 2
    fn(Word) -> int64 closure = lambda item: len(item.text) + offset
    assert bisect.bisect(words, 5, key=closure) == 3
    bisect.insort_left(words, Word(text="ddd"), key=word_length)
    bisect.insort_right(words, Word(text="eee"), key=closure)
    assert words[1].text == "ddd"
    assert words[4].text == "eee"
    assert bisect.bisect(["a", "bbb"], 3, key=len) == 2
    try:
        bisect.insort(words, Word(text="broken"), key=checked_length)
        assert False
    except ValueError:
        assert len(words) == 5
    words[2] = Word(text="broken")
    try:
        bisect.insort(words, Word(text="zzz"), key=checked_length)
        assert False
    except ValueError:
        assert len(words) == 5
        assert words[2].text == "broken"
    list[Word] empty = []
    assert bisect.bisect(empty, 1, key=checked_length) == 0


def main():
    projections()
    bounds()
    ordered_elements()
    # bisect_left / bisect_right over a sorted @derive(Ord) struct list. Ordered
    # lexicographically by (x, y), so the second key matters when x ties.
    list[Pt] xs = [Pt(x=1, y=0), Pt(x=3, y=2), Pt(x=5, y=0)]
    print(str(bisect.bisect_left(xs, Pt(x=0, y=0))))  # 0
    print(str(bisect.bisect_left(xs, Pt(x=2, y=0))))  # 1
    print(str(bisect.bisect_left(xs, Pt(x=3, y=1))))  # 1  (3,1) < (3,2)
    print(str(bisect.bisect_left(xs, Pt(x=3, y=2))))  # 1  equal, leftmost
    print(str(bisect.bisect_right(xs, Pt(x=3, y=2))))  # 2  equal, rightmost
    print(str(bisect.bisect_left(xs, Pt(x=3, y=5))))  # 2  (3,5) > (3,2)
    print(str(bisect.bisect_left(xs, Pt(x=9, y=0))))  # 3

    # insort keeps the list sorted.
    bisect.insort_left(xs, Pt(x=2, y=0))
    bisect.insort_right(xs, Pt(x=4, y=0))
    print(pts(xs))  # (1,0)(2,0)(3,2)(4,0)(5,0)

    # left vs right placement among equal elements (hand-written __cmp__).
    list[Money] ms = [
        Money(cents=10),
        Money(cents=20),
        Money(cents=20),
        Money(cents=30),
    ]
    print(str(bisect.bisect_left(ms, Money(cents=20))))  # 1
    print(str(bisect.bisect_right(ms, Money(cents=20))))  # 3
    bisect.insort_left(ms, Money(cents=20))
    print(cents(ms))  # 10,20,20,20,30
    bisect.insort_right(ms, Money(cents=25))
    print(cents(ms))  # 10,20,20,20,25,30
