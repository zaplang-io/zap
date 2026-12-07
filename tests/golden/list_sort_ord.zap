# Golden fixture: `sort()` / `sorted()` and iterable `min()` / `max()` over an
# ordered `value struct` (zaplang-io/zap#2329). An element type that provides a
# three-way `__cmp__` — via `@derive(Ord)` or hand-written (D-0047) — now orders
# directly, dispatching to that `__cmp__` like the `< <= > >=` operators and
# CPython. Before #2329 the list sort/reduce lowering word-compared the raw
# element and rejected every struct, so `list[Uuid]` / `list[Date]` / `list[Time]`
# and every ordered value struct failed at lowering. `key=` stays an optional
# projection, not a requirement for an already-ordered type.
#
# This proves the RUNTIME ordering (a `zap ir` dump proves only that it lowers):
# every case prints the ordered result, so a regression in the comparator sort or
# the min/max reduce shows as a stdout diff. Covered here: a plain `@derive(Ord)`
# user struct, a hand-written `__cmp__`, `list[Uuid]` / `list[Date]` / `list[Time]`,
# ascending + `reverse=True`, in-place `sort()` vs copying `sorted()` (input left
# unchanged), `min` / `max` with and without `default=`, duplicate-element
# stability, an empty list (raising `min([])` caught, and the `default=` fallback),
# and a single-element list. Negative cases (an unordered value struct still errors
# with an actionable "@derive(Ord) … or pass key=" message) are host lowering tests
# in `crates/ir/tests/list_sort_ord_dispatch_2329.rs`.

import uuid
import datetime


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


def uuids(list[uuid.Uuid] xs) -> str:
    auto out = ""
    auto first = True
    for u in xs:
        if first:
            out = out + str(u)
            first = False
        else:
            out = out + "\n" + str(u)
    return out


def main():
    # --- a plain @derive(Ord) user struct: sort orders by (x, y) ------------
    list[Pt] ps = [Pt(x=2, y=0), Pt(x=1, y=9), Pt(x=1, y=0)]
    ps.sort()
    print(pts(ps))  # (1,0)(1,9)(2,0)
    ps.sort(reverse=True)
    print(pts(ps))  # (2,0)(1,9)(1,0)

    # sorted() returns a new list; the input is left untouched.
    list[Pt] src = [Pt(x=3, y=0), Pt(x=1, y=0), Pt(x=2, y=0)]
    auto out = sorted(src)
    print(pts(out))  # (1,0)(2,0)(3,0)
    print(pts(src))  # (3,0)(1,0)(2,0)  (unchanged)

    # min() / max() over the ordered struct.
    auto lo = min(src)
    auto hi = max(src)
    print(str(lo.x))  # 1
    print(str(hi.x))  # 3

    # --- a hand-written __cmp__; duplicate-element stability ----------------
    list[Money] ms = [
        Money(cents=30),
        Money(cents=10),
        Money(cents=10),
        Money(cents=20),
    ]
    ms.sort()
    print(cents(ms))  # 10,10,10 -> 10,10,20,30
    print(cents(sorted(ms, reverse=True)))  # 30,20,10,10
    print(str(min(ms).cents))  # 10
    print(str(max(ms).cents))  # 30

    # --- empty and single-element lists -------------------------------------
    list[Pt] empty = []
    empty.sort()  # a no-op, not an error
    print(str(len(empty)))  # 0
    auto d = min(empty, default=Pt(x=7, y=7))
    print(str(d.x))  # 7
    try:
        auto bad = max(empty)
        print("no raise")
    except ValueError:
        print("caught")  # min()/max() of an empty sequence
    list[Pt] one = [Pt(x=5, y=5)]
    one.sort()
    print(pts(one))  # (5,5)
    print(str(min(one).x))  # 5

    # --- list[Uuid]: ordered by the 16 raw bytes (NIL < NAMESPACE_DNS < MAX) -
    list[uuid.Uuid] us = [uuid.MAX, uuid.NIL, uuid.NAMESPACE_DNS]
    us.sort()
    print(uuids(us))
    print(str(min(us)))  # 00000000-0000-0000-0000-000000000000
    print(str(max(us)))  # ffffffff-ffff-ffff-ffff-ffffffffffff

    # --- list[Date] / list[Time]: derived chronological order ---------------
    auto ds = [
        datetime.date(2021, 6, 15),
        datetime.date(2020, 1, 1),
        datetime.date(2020, 12, 31),
    ]
    ds.sort()
    print(datetime.isoformat(ds[0]))  # 2020-01-01
    print(datetime.isoformat(ds[1]))  # 2020-12-31
    print(datetime.isoformat(ds[2]))  # 2021-06-15
    print(datetime.isoformat(min(ds)))  # 2020-01-01
    print(datetime.isoformat(max(ds)))  # 2021-06-15

    auto ts = [
        datetime.time(17, 30, 0),
        datetime.time(9, 0, 0),
        datetime.time(13, 5, 9),
    ]
    auto sorted_ts = sorted(ts)
    print(datetime.isoformat(sorted_ts[0]))  # 09:00:00
    print(datetime.isoformat(sorted_ts[1]))  # 13:05:09
    print(datetime.isoformat(sorted_ts[2]))  # 17:30:00
    print(datetime.isoformat(min(ts)))  # 09:00:00
    print(datetime.isoformat(max(ts)))  # 17:30:00
