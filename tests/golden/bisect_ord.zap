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


def main():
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
