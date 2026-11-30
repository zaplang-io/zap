# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 23 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import math
import random

# === case: assoc_functions ===
# Associated functions on struct/enum types (#1260): a receiverless `def` (its
# first parameter is not `self`) is an associated function, callable only as
# `Type.func(...)`. This exercises a named constructor, an alternate constructor
# from bytes, keyword arguments, a non-self return type, coexistence with an
# instance method and the field constructor, and an enum associated function
# alongside D-0046 tier-3 variant construction.

struct Message:
    int64 id
    bytes payload

    # Named constructor (associated — no self).
    def query(int64 id) -> Message:
        return Message(id, b"")

    # Alternate constructor from a wire buffer: the first byte is the id.
    def from_wire(bytes data) -> Message:
        return Message(int64(data[0]), data)

    # Multi-arg associated constructor.
    def tagged(int64 id, bytes payload) -> Message:
        return Message(id, payload)

    # An associated function returning a non-self type.
    def kind() -> str:
        return "message"

    # Instance method (has self) — stays callable only on a value.
    def to_wire(self) -> bytes:
        return self.payload

enum Signal:
    LOW
    HIGH

    # Associated function on an enum, returning the enum.
    def on() -> Signal:
        return Signal.HIGH

enum Shape:
    Circle(f64 r)
    Square(f64 s)

    # Associated (named) constructor returning a tier-3 variant.
    def unit_circle() -> Shape:
        return Shape.Circle(1.0)

def c0_main():
    # Named constructor returning the declaring type.
    auto a = Message.query(42)
    print(a.id)  # 42

    # Keyword argument at the call site.
    auto b = Message.query(id=7)
    print(b.id)  # 7

    # Alternate constructor from bytes; instance method on the result.
    auto c = Message.from_wire(bytes([5, 104, 105]))
    print(c.id)  # 5
    print(len(c.to_wire()))  # 3

    # Multi-arg associated constructor, mixed positional + keyword.
    auto d = Message.tagged(9, payload=b"abcd")
    print(d.id)  # 9
    print(len(d.to_wire()))  # 4

    # Associated function with a non-self return type.
    print(Message.kind())  # message

    # The positional field constructor still works alongside the named ones.
    auto e = Message(1, b"xy")
    print(e.id)  # 1
    print(len(e.to_wire()))  # 2

    # Enum associated function + a tier-1 variant value.
    auto s = Signal.on()
    print(s == Signal.HIGH)  # True

    # Enum named constructor returning a tier-3 variant; variant construction
    # (`Shape.Circle(...)`) still resolves alongside it.
    auto u = Shape.unit_circle()
    match u:
        case Shape.Circle(r):
            print(r)  # 1
        case Shape.Square(s):
            print(s)

# === case: bisect ===
# Golden fixture: bisect search + insort over a sorted list[int64] (ticket #102).
#
# bisect_left/right give the insertion point (left/right of equal elements);
# insort_left/right insert in place keeping the list sorted.
def c1_main():
    auto xs = [1, 3, 5, 7]
    print(bisect.bisect_left(xs, 5))
    print(bisect.bisect_right(xs, 5))
    print(bisect.bisect_left(xs, 4))
    print(bisect.bisect_left(xs, 0))
    print(bisect.bisect_right(xs, 9))
    bisect.insort_left(xs, 4)
    # xs == [1, 3, 4, 5, 7]
    bisect.insort_right(xs, 5)
    # xs == [1, 3, 4, 5, 5, 7]
    print(len(xs))
    print(xs[2])
    print(xs[3])
    print(xs[4])
    print(bisect.bisect_left(xs, 5))
    print(bisect.bisect_right(xs, 5))

# === case: bisect_generic ===
# Golden fixture: bisect over a non-int64 sorted list (#983).
#
# The re-skinned `bisect` works over any `Comparable` list element: str (ordered
# byte-wise) and float64 (IEEE total order), not just int64. The element kind is
# read off the list's type and selects the runtime comparator.
def c2_main():
    auto words = ["apple", "mango", "pear"]
    print(bisect.bisect_left(words, "mango"))
    print(bisect.bisect_right(words, "mango"))
    print(bisect.bisect_left(words, "kiwi"))
    bisect.insort_left(words, "cherry")
    # words == [apple, cherry, mango, pear]
    print(len(words))
    print(words[1])
    auto nums = [1.5, 2.5, 3.5]
    print(bisect.bisect_left(nums, 2.5))
    print(bisect.bisect_right(nums, 2.5))
    bisect.insort_right(nums, 2.5)
    # nums == [1.5, 2.5, 2.5, 3.5]
    print(len(nums))
    print(bisect.bisect_left(nums, 2.5))
    print(bisect.bisect_right(nums, 2.5))

# === case: bisect_kwargs ===
# Golden fixture: bisect keyword & reordered argument binding (#998, D-0204).
#
# bisect_left/right and insort_left/right take Python-style keyword arguments
# (a, x) in any order. A reordered call (`x=` before `a=`) must still place the
# list in slot 0 and the value in slot 1 — the central seam reorder runs before
# bisect's per-method lowering, which reads purely by position and mutates the
# list in place for insort. Results must match the positional golden exactly.
def c3_main():
    auto xs = [1, 3, 5, 7]
    print(bisect.bisect_left(a=xs, x=5))
    # reordered: value before list
    print(bisect.bisect_right(x=5, a=xs))
    print(bisect.bisect_left(x=4, a=xs))
    # insort by keyword (in-place mutation of the reordered slot-0 list)
    bisect.insort_left(a=xs, x=4)
    # xs == [1, 3, 4, 5, 7]
    bisect.insort_right(x=5, a=xs)
    # xs == [1, 3, 4, 5, 5, 7]
    print(len(xs))
    print(xs[2])
    print(bisect.bisect_left(a=xs, x=5))
    print(bisect.bisect_right(x=5, a=xs))

# === case: bytearray_aliasing ===
# Golden fixture: the bytearray no-aliasing guarantee (#1385).
#
# bytearray(b) COPIES into a fresh buffer — mutating the result must never write
# the source `bytes`. bytes(ba) likewise snapshots, and bytearray(ba) copies, so
# later mutation of one never changes the other.
def c4_main():
    auto src = b"abc"
    auto a = bytearray(src)
    a[0] = 90  # Z
    a.append(33)  # !
    print(str(src, "utf-8"))  # abc   (source bytes unchanged)
    print(str(bytes(a), "utf-8"))  # Zbc!

    # bytes(bytearray) snapshots: mutating the bytearray afterwards does not
    # change the returned bytes.
    auto snap = bytes(a)
    a[0] = 65  # A
    a.append(63)  # ?
    print(str(snap, "utf-8"))  # Zbc!  (snapshot unchanged)
    print(str(bytes(a), "utf-8"))  # Abc!?

    # bytearray(bytearray) copies: the copy is independent of the original.
    auto b = bytearray(a)
    b[0] = 88  # X
    print(str(bytes(a), "utf-8"))  # Abc!?  (original unchanged)
    print(str(bytes(b), "utf-8"))  # Xbc!?

# === case: bytearray_basics ===
# Golden fixture: the `bytearray` mutable byte buffer (#1385).
#
# Constructors (bytes, int length, empty, list[int], bytearray copy, str), indexed
# get/set (-> int64 in 0..=255), append / extend (bytes|bytearray|list[int]), += and
# `a + b` (a NEW bytearray), `bytes(ba)` round-trip, len, equality vs bytes and
# bytearray by content, byte-wise iteration (ints), and a slice read.
def c5_main():
    # bytearray(bytes): a mutable copy.
    auto a = bytearray(b"abc")
    print(len(a))  # 3
    print(a[0])  # 97
    print(a[-1])  # 99

    # indexed set, in place.
    a[0] = 65
    print(a[0])  # 65
    print(str(bytes(a), "utf-8"))  # Abc

    # append one byte; extend with bytes / bytearray / list[int].
    a.append(100)  # d
    a.extend(b"ef")
    auto other = bytearray([103, 104])  # gh
    a.extend(other)
    a.extend([105, 106])  # ij
    print(str(bytes(a), "utf-8"))  # Abcdefghij
    print(len(a))  # 10

    # += (in-place extend): bytes, bytearray, list[int].
    a += b"KL"
    a += other  # gh
    a += [77]  # M
    print(str(bytes(a), "utf-8"))  # AbcdefghijKLghM
    print(len(a))  # 15

    # a + b -> a NEW bytearray; the operands are unchanged.
    auto p = bytearray(b"foo")
    auto q = bytearray(b"bar")
    auto r = p + q
    print(str(bytes(r), "utf-8"))  # foobar
    print(str(bytes(p), "utf-8"))  # foo  (unchanged)
    auto r2 = p + b"XYZ"  # bytearray + bytes
    print(str(bytes(r2), "utf-8"))  # fooXYZ

    # zero-filled, empty, from list[int], from str.
    auto z = bytearray(4)
    print(len(z))  # 4
    print(z[0])  # 0
    auto e = bytearray()
    print(len(e))  # 0
    auto fl = bytearray([120, 121, 122])
    print(str(bytes(fl), "utf-8"))  # xyz
    auto fs = bytearray("hi")
    print(str(bytes(fs), "utf-8"))  # hi

    # equality vs bytes and bytearray, by content.
    print(str(p == b"foo"))  # True
    print(str(p == bytearray(b"foo")))  # True
    print(str(p == q))  # False
    print(str(p != q))  # True

    # byte-wise iteration yields int64 0..255.
    auto s = bytearray(b"ABC")
    int64 total = 0
    for by in s:
        total = total + by
    print(total)  # 198

    # slice read -> a fresh bytearray.
    auto sub = s[1:3]
    print(str(bytes(sub), "utf-8"))  # BC
    print(len(sub))  # 2

# === case: bytearray_errors ===
# Golden fixture: bytearray catchable faults (#1385).
#
# An out-of-range index raises a catchable IndexError (get and set); a value
# outside 0..=255 raises a catchable ValueError (set, append, extend(list)); a
# negative constructor count and a zero slice step each raise ValueError. After a
# caught fault the bytearray is intact.
def c6_main():
    auto a = bytearray(b"abc")

    # index out of range (get) -> IndexError
    try:
        int64 x = a[5]
        print(x)
    except IndexError:
        print("get IndexError")

    # index out of range (set) -> IndexError
    try:
        a[5] = 1
    except IndexError:
        print("set IndexError")

    # value out of range (set) -> ValueError
    try:
        a[0] = 256
    except ValueError:
        print("set ValueError")

    # value out of range (append) -> ValueError
    try:
        a.append(-1)
    except ValueError:
        print("append ValueError")

    # value out of range in extend(list[int]) -> ValueError
    try:
        a.extend([300])
    except ValueError:
        print("extend ValueError")

    # negative count in the constructor -> ValueError
    try:
        auto bad = bytearray(-1)
        print(len(bad))
    except ValueError:
        print("ctor ValueError")

    # a zero slice step -> ValueError
    try:
        auto sl = a[::0]
        print(len(sl))
    except ValueError:
        print("slice ValueError")

    # the bytearray is intact after the caught faults.
    print(str(bytes(a), "utf-8"))  # abc
    print(len(a))  # 3

# === case: collection_ordering ===
# Golden fixture: ordering comparisons on collections (#1334), the ordering
# sibling of the equality fix (#1328). `set` has Python's subset/superset partial
# order; `deque` has Python's lexicographic ordering. `dict`, `heap`, and `oset`
# are not orderable and are rejected at compile time, so they cannot appear here
# (covered by the sema/lowering tests).
#
# Output is strictly boolean. Set membership order is unspecified/seed-dependent,
# but subset/superset results are order-independent; deque ordering is
# deterministic. Neither depends on iteration order.

def c7_main():
    # --- set subset / superset: a is a proper subset of b ---
    set[int64] a = {1, 2}
    set[int64] b = {1, 2, 3}
    print(str(a <= b))  # True: subset
    print(str(a < b))  # True: proper subset
    print(str(a >= b))  # False
    print(str(a > b))  # False
    print(str(b >= a))  # True: superset
    print(str(b > a))  # True: proper superset
    print(str(b <= a))  # False
    print(str(b < a))  # False

    # --- equal sets (built reordered): subset both ways, never proper ---
    set[int64] c = {2, 1}
    print(str(a <= c))  # True
    print(str(a < c))  # False: equal, not proper
    print(str(a >= c))  # True
    print(str(a > c))  # False

    # --- incomparable sets: neither is a subset of the other ---
    set[int64] d = {2, 3}
    print(str(a <= d))  # False
    print(str(d <= a))  # False
    print(str(a < d))  # False
    print(str(a > d))  # False

    # --- empty set is a subset of everything ---
    set[int64] e = set[int64]()
    set[int64] e2 = set[int64]()
    print(str(e <= a))  # True
    print(str(e < a))  # True: proper (a is non-empty)
    print(str(a <= e))  # False
    print(str(a < e))  # False
    print(str(e <= e2))  # True
    print(str(e < e2))  # False: equal (both empty)

    # --- str members ---
    print(str({"a"} <= {"a", "b"}))  # True
    print(str({"a", "b"} > {"a"}))  # True

    # --- deque lexicographic ordering ---
    deque[int64] qa = deque[int64]()
    qa.append(1)
    qa.append(2)
    qa.append(3)
    deque[int64] qb = deque[int64]()
    qb.append(1)
    qb.append(2)
    qb.append(3)
    print(str(qa < qb))  # False: equal
    print(str(qa <= qb))  # True
    print(str(qa >= qb))  # True
    print(str(qa > qb))  # False

    # --- first differing element decides ---
    deque[int64] qc = deque[int64]()
    qc.append(1)
    qc.append(2)
    qc.append(4)
    print(str(qa < qc))  # True: 3 < 4 at index 2
    print(str(qa > qc))  # False
    print(str(qa <= qc))  # True
    print(str(qc > qa))  # True

    # --- a prefix is smaller than its extension ---
    deque[int64] qp = deque[int64]()
    qp.append(1)
    qp.append(2)
    print(str(qp < qa))  # True: [1,2] is a prefix of [1,2,3]
    print(str(qp <= qa))  # True
    print(str(qp > qa))  # False
    print(str(qa > qp))  # True

    # --- the first element dominates later ones ---
    deque[int64] qx = deque[int64]()
    qx.append(2)
    deque[int64] qy = deque[int64]()
    qy.append(1)
    qy.append(9)
    qy.append(9)
    print(str(qx < qy))  # False: 2 > 1 at index 0
    print(str(qx > qy))  # True

    # --- empty deques ---
    deque[int64] qe = deque[int64]()
    deque[int64] qf = deque[int64]()
    print(str(qe < qf))  # False: equal (both empty)
    print(str(qe <= qf))  # True
    deque[int64] qone = deque[int64]()
    qone.append(1)
    print(str(qe < qone))  # True: empty is a prefix of [1]
    print(str(qone > qe))  # True

    # --- str deque ---
    deque[str] sa = deque[str]()
    sa.append("a")
    sa.append("b")
    deque[str] sc = deque[str]()
    sc.append("a")
    sc.append("c")
    print(str(sa < sc))  # True: "b" < "c" at index 1
    print(str(sc > sa))  # True

    print("done")

# === case: collection_structural_eq ===
# Golden fixture: structural collection equality (#1328). The dict counterpart to
# the list-equality fix (#1239), widened across the core collections.
#
# Before the fix, `==` / `!=` on dict / set / deque / oset fell through to the
# generic comparison path, which compared the two container *headers* by pointer:
# two separately allocated containers with equal contents reported unequal. This
# fixture is the intent documentation. It builds separately allocated containers
# and asserts value equality, then exercises reordering, differing length,
# differing contents, emptiness, nesting, and identity.
#
# dict / set / oset iteration order is unspecified and seed-dependent (wyhash), so
# this fixture prints ONLY boolean results of ==/!=/is — never a container's repr
# or iteration order. dict and set equality are order-INDEPENDENT; deque and oset
# equality are order-SENSITIVE sequence equality (oset's insertion order is
# observable and is why it is distinct from set). `heap` has no value equality
# (its internal order is implementation-defined), so it is rejected at compile
# time and cannot appear here; that is covered by the sema/lowering tests.

def c8_main():
    # --- dict[str, int64]: equal, built in a different key order ---
    dict[str, int64] left = {"x": 1, "y": 2}
    dict[str, int64] right = {"y": 2, "x": 1}
    print(str(left is not right))  # True: distinct allocations
    print(str(left == right))  # True: equal entries, order-independent
    print(str(left != right))  # False
    print(str(left is left))  # True: identity preserved

    # --- dict: unequal value, missing/extra key, differing length ---
    print(str({"x": 1} == {"x": 2}))  # False: value differs
    print(str({"x": 1, "y": 2} == {"x": 1, "z": 2}))  # False: a key differs
    print(str({"x": 1} == {"x": 1, "y": 2}))  # False: length differs
    print(str({"x": 1} != {"x": 1, "y": 2}))  # True

    # --- dict: empty maps compare equal, still distinct allocations ---
    dict[str, int64] e1 = {}
    dict[str, int64] e2 = {}
    print(str(e1 == e2))  # True
    print(str(e1 is not e2))  # True

    # --- dict[int64, int64]: integer keys, reordered ---
    print(str({1: 10, 2: 20} == {2: 20, 1: 10}))  # True

    # --- dict whose VALUE type supplies its own equality (nested list, #1239) ---
    dict[str, list[int64]] la = {"a": [1, 2], "b": [3]}
    dict[str, list[int64]] lb = {"b": [3], "a": [1, 2]}
    print(str(la == lb))  # True: recurses into structural list equality
    print(str({"a": [1, 2]} == {"a": [1, 9]}))  # False: nested list differs

    # --- dict whose VALUE type is itself a dict (recurse into dict equality) ---
    dict[str, dict[str, int64]] da = {"g": {"x": 1, "y": 2}}
    dict[str, dict[str, int64]] db = {"g": {"y": 2, "x": 1}}
    print(str(da == db))  # True: nested dict equal, order-independent

    # --- otel-style aggregation shape (zaplang-io/otel#3): two measurements built
    # from equal attribute sets (different insertion order) must compare equal, so
    # they aggregate into one stream. ---
    dict[str, str] attrs_a = {"service": "api", "region": "us"}
    dict[str, str] attrs_b = {"region": "us", "service": "api"}
    print(str(attrs_a == attrs_b))  # True: same attribute set -> one stream

    # --- set[int64]: membership-based, order-independent ---
    set[int64] sa = {1, 2, 3}
    set[int64] sb = {3, 2, 1}
    print(str(sa is not sb))  # True
    print(str(sa == sb))  # True: same members
    print(str(sa != sb))  # False
    print(str({1, 2} == {1, 2, 3}))  # False: length differs
    print(str({1, 2, 3} == {1, 2, 4}))  # False: a member differs
    set[int64] se1 = set[int64]()
    set[int64] se2 = set[int64]()
    print(str(se1 == se2))  # True: empty sets equal
    print(str({"a", "b"} == {"b", "a"}))  # True: str members, order-independent

    # --- deque[int64]: order-SENSITIVE, length-sensitive, element-wise ---
    deque[int64] qa = deque[int64]()
    qa.append(1)
    qa.append(2)
    qa.append(3)
    deque[int64] qb = deque[int64]()
    qb.append(1)
    qb.append(2)
    qb.append(3)
    print(str(qa is not qb))  # True: distinct allocations
    print(str(qa == qb))  # True: equal in order
    print(str(qa != qb))  # False
    deque[int64] qrev = deque[int64]()
    qrev.append(3)
    qrev.append(2)
    qrev.append(1)
    print(str(qa == qrev))  # False: order-sensitive
    deque[int64] qshort = deque[int64]()
    qshort.append(1)
    qshort.append(2)
    print(str(qa == qshort))  # False: length differs
    deque[int64] qe1 = deque[int64]()
    deque[int64] qe2 = deque[int64]()
    print(str(qe1 == qe2))  # True: empty deques equal
    auto qalias = qa
    print(str(qalias is qa))  # True: same allocation
    print(str(qalias == qa))  # True

    # --- oset[int64]: order-SENSITIVE sequence equality, deduplicated ---
    oset[int64] oa = oset[int64]([1, 2, 3])
    oset[int64] ob = oset[int64]([1, 2, 3])
    print(str(oa is not ob))  # True
    print(str(oa == ob))  # True: equal in order
    print(str(oa == oset[int64]([3, 2, 1])))  # False: order-sensitive
    print(str(oa == oset[int64]([1, 2])))  # False: length differs
    print(str(oset[int64]([1, 1, 2]) == oset[int64]([1, 2])))  # True: dedup, same order
    oset[int64] oe1 = oset[int64]([])
    oset[int64] oe2 = oset[int64]([])
    print(str(oe1 == oe2))  # True: empty osets equal
    print(str(oset[str](["a", "b"]) == oset[str](["a", "b"])))  # True: str elements

    print("done")

# === case: comp_multi_clause ===
# Golden fixture: comprehensions with multiple `for` clauses and interleaved
# `if` filters (#599). Nested `for`s iterate outer-to-inner, left to right, and
# each `if` filters the clauses to its left. Covers a two-`for` list
# comprehension with a trailing filter, a first-clause filter feeding a second
# `for`, a two-`for` dict comprehension, and a two-`for` set comprehension.
# Sums and lengths are order-independent.
def c9_main():
    list[int64] xs = [1, 2, 3]
    list[int64] ys = [1, 2, 3]

    # pairs with x != y: 1*2, 1*3, 2*1, 2*3, 3*1, 3*2 -> sum 22, count 6
    list[int64] prod = [x * y for x in xs for y in ys if x != y]
    auto sp = 0
    for p in prod:
        sp = sp + p
    print(sp)
    print(len(prod))

    # first-clause filter, then a second `for`: x in {1,2}, y in {1,2}
    # -> 1+1, 1+2, 2+1, 2+2 -> sum 12, count 4
    list[int64] sums = [x + y for x in range(3) if x > 0 for y in range(3) if y > 0]
    auto ssum = 0
    for v in sums:
        ssum = ssum + v
    print(ssum)
    print(len(sums))

    # two-`for` dict comprehension: keys 0,1,10,11; values 0,1,1,2 -> sum 4
    dict[int64, int64] grid = {x * 10 + y: x + y for x in range(2) for y in range(2)}
    auto gsum = 0
    for k in grid.keys():
        gsum = gsum + grid[k]
    print(gsum)
    print(len(grid))

    # two-`for` set comprehension: {0,1,2,10,11,12} -> len 6
    set[int64] cells = {x + y for x in [0, 10] for y in [0, 1, 2]}
    print(len(cells))

# === case: comp_struct_filter ===
# Golden fixture (#573): a list comprehension that filters structs by a field
# in the `if` guard — `[p for p in ps if p.age > 18]` over a `list[P]`. A
# language review reported this ICEd codegen (struct-field access inside a
# comprehension guard). This guards that path and also reads a field off the
# filtered elements so the struct values, not just the count, are exercised.
# Input order is preserved by the comprehension, so the output is deterministic.
struct P:
    int64 age

def c10_main():
    list[P] ps = [P(age=10), P(age=20), P(age=30)]
    auto adults = [p for p in ps if p.age > 18]
    print(len(adults))  # 2
    print(adults[0].age)  # 20
    print(adults[1].age)  # 30

# === case: comp_user ===
# Golden fixture: a comprehension over a user-defined iterable (iteration
# protocol, D-0048). `[x*x for x in Range(1,5) if x != 3]` = [1, 4, 16]; summing
# the result list gives 21.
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

def c11_main():
    auto squares = [x * x for x in Range(lo=1, hi=5) if x != 3]
    auto total = 0
    for s in squares:
        total = total + s
    print(total)

# === case: container_repr_nested_tuple ===
# Golden fixture: a container whose elements are a variadic `tuple[T]`
# (`Elem::VarTuple`) reprs by recursing into each tuple's `(…)` form (#1516).
# The synthesized `$crepr$N` container renderer derived its name from the memo
# map's length only AFTER building its (recursive) body, so an element whose own
# renderer was synthesized mid-body (a nested container) collided on the same
# `$crepr$N` name and shadowed the outer renderer at link time — the container
# then rendered with the wrong element renderer (the elements printed as their
# raw buffer words). Reserving the memo name BEFORE building the body gives each
# nested renderer a distinct index. No prior top-level `print` of the inner type
# is done here, so the inner renderer is forced to synthesize mid-body and the
# regression is actually exercised (a prior print would pre-cache and mask it).
def c12_main():
    # the headline repro: a list of tuples
    print([tuple([1, 2]), tuple([3, 4])])  # [(1, 2), (3, 4)]

    # a single-element inner tuple keeps its trailing comma inside the container
    print([tuple([9])])  # [(9,)]

    # str-element tuples: element repr quotes the strings
    print([tuple(["x"]), tuple(["y", "z"])])  # [('x',), ('y', 'z')]

    # a dict whose values are tuples (keys snapshot in stable order here: one key)
    print({"a": tuple([1, 2])})  # {'a': (1, 2)}

    # a single-element set of a tuple (deterministic repr; set order is otherwise
    # unspecified, #1066)
    print(set([tuple([1, 2])]))  # {(1, 2)}

    # deeper nesting: a list of lists of tuples — all three renderers synthesize
    # in one nested pass
    print([[tuple([1, 2])], [tuple([3])]])  # [[(1, 2)], [(3,)]]

    # indexing still reads back the precise tuple (unchanged by the fix)
    auto nested = [tuple([5, 6]), tuple([7, 8])]
    print(nested[0])  # (5, 6)
    print(nested[1][1])  # 8

# === case: container_truthiness ===
# Golden fixture (#382): container truthiness in boolean contexts.
# A list or dict is falsy when empty and truthy otherwise (Python / D-0022),
# covering if / else / not / while / and / or with empty and non-empty values.
def c13_main():
    list[int64] empty = []
    list[int64] full = [1, 2, 3]
    dict[str, int64] ed = {}
    dict[str, int64] fd = {"a": 1}

    # Bare `if` on a non-empty list, and `if not` on an empty one.
    if full:
        print("full-list-truthy")
    if not empty:
        print("empty-list-falsy")

    # `if`/`else` on dicts.
    if ed:
        print("UNREACHABLE")
    else:
        print("empty-dict-falsy")
    if fd:
        print("full-dict-truthy")

    # `while` condition on a container: non-empty enters, empty is skipped.
    while full:
        print("while-list-truthy")
        break
    while empty:
        print("UNREACHABLE")
    print("while-empty-skipped")

    # `and` / `or` operands are containers (Python-style, D-0022).
    if full and fd:
        print("and-both-truthy")
    if empty or full:
        print("or-picks-truthy")
    if not (empty and full):
        print("and-short-circuits")

# === case: genexpr_lazy ===
# Golden fixture: bare generator expressions `(x for x in xs)` (#596, epic #614
# D4). A genexpr is LAZY — it yields on demand through the I#67 generator
# machinery and builds no intermediate list.
#
# (1) Laziness proof: `tap(x)` prints a marker `200 + x` as each element is
#     produced, then returns it. A genexpr over `range(5)`, consumed by a `for`
#     loop that breaks after 2 elements, runs `tap` for ONLY those 2 — so markers
#     200 and 201 print but 202, 203, 204 never do. The interleaving (marker,
#     then the doubled value) shows elements are pulled one at a time, not up
#     front. (The genexpr drives a plain `range`, not another generator — a
#     genexpr nested inside a generator is the "nested generators" case I#67
#     deferred.)
# (2) `sum(x*x for x in range(5))` as the sole call argument sums 0+1+4+9+16=30
#     with no intermediate list.
# (3) A genexpr bound to a name is a standalone Iterator consumed once: filtering
#     xs for y > 2 gives 3 and 4, summing to 7.
def tap(int64 x) -> int64:
    print(200 + x)
    return x

def c14_main():
    # (1) lazy consumption with an early break over a side-effecting element
    auto count = 0
    for v in (tap(x) * 2 for x in range(5)):
        print(v)
        count = count + 1
        if count == 2:
            break

    # (2) sum over a genexpr — no intermediate list
    print(sum((x * x for x in range(5))))

    # (3) a genexpr bound to a name, then consumed lazily by a for-loop
    list[int64] xs = [1, 2, 3, 4]
    auto g = (y for y in xs if y > 2)
    auto s = 0
    for z in g:
        s = s + z
    print(s)

# === case: grouped_import ===
# Golden fixture: the grouped multi-import form (I#70, D-0052). The parentheses
# allow the list to span several lines (implicit continuation) and end with a
# trailing comma; each listed module desugars to its own import. `random` is
# seeded so the draw is deterministic.


def c15_main():
    random.seed(7)
    print(int64(math.floor(9.9)))  # 9
    print(int64(math.ceil(0.1)))  # 1
    auto xs = [10, 20, 30]
    int64 c = random.choice(xs)  # seeded -> a member of xs
    if c == 10 or c == 20 or c == 30:
        print(1)
    else:
        print(0)

# === case: index_infer_optional ===
# Subscript, slice, tuple-literal, and comprehension arguments infer a generic
# type argument from information already present (#1131), siblings of #1117
# (unary) and #1128 (binary). A subscript yields the base container's
# element/value type, a slice yields the base's own type, a tuple literal yields
# tuple[...], and a list/set/dict comprehension yields list/set/dict of its
# element. This pins the value and inferred-type round-trips through unwrap().
# dict/set iteration order is unspecified (#1066), so set/dict results are
# probed by is_some()/key-lookup rather than printed as a whole.
struct Box[T]:
    T item

def wrap[T](T x) -> Optional[T]:
    return Optional.Some(x)

def c16_main():
    # Subscript -> element / value type
    list[int64] xs = [10, 20, 30]
    print(Optional.Some(xs[0]).unwrap())  # 10
    str s = "hi"
    print(Optional.Some(s[0]).unwrap())  # h  (str index -> char)
    dict[str, int64] d = {"k": 7}
    print(Optional.Some(d["k"]).unwrap())  # 7  (dict value type)
    auto data = b"A"
    print(Optional.Some(data[0]).unwrap())  # 65  (bytes index -> int64)
    # Slice -> the base container's own type
    print(Optional.Some(xs[0:2]).unwrap())  # [10, 20]
    print(Optional.Some(s[0:2]).unwrap())  # hi
    # Tuple literal -> tuple[...]
    print(Optional.Some((1, 2)).unwrap())  # (1, 2)
    print(Optional.Some((1, "a")).unwrap())  # (1, 'a')
    # List comprehension -> list[elem]
    print(Optional.Some([x * 2 for x in xs]).unwrap())  # [20, 40, 60]
    # Set / dict comprehensions infer; order is unspecified, so probe
    print(Optional.Some({x for x in xs}).is_some())  # True
    auto dc = Optional.Some({x: x * x for x in xs})
    print(dc.unwrap()[10])  # 100  (dict[int64, int64] built from a list)
    # The auto-binding propagation path (the issue's exact shape)
    auto e = xs[0]
    print(Optional.Some(e).unwrap())  # 10
    # General: the same inferer drives a user generic struct and a generic fn
    print(Box(xs[1]).item)  # 20
    print(wrap([x for x in xs]).unwrap())  # [10, 20, 30]

# === case: map_filter_builtin ===
# Golden fixture: map() / filter() built-ins (#1390). Both materialize to a
# `list` (the `reversed` model), so they compose with `for`, `list()`, and
# `sum()`. `map(func, *lists)` applies `func` across one or more lists, stopping
# at the shortest, into a `list[R]` (R = `func`'s return type); `filter(pred,
# list)` keeps the elements for which `pred` is truthy, preserving the element
# type. Named-function callees here; closures / method values and strictly-lazy
# adapters are documented follow-ups.

def square(int64 x) -> int64:
    return x * x

def add(int64 a, int64 b) -> int64:
    return a + b

def is_even(int64 x) -> bool:
    return x % 2 == 0

def c17_main():
    # --- map over one list ---
    list[int64] ys = map(square, [1, 2, 3, 4])
    print(ys)  # [1, 4, 9, 16]
    print(len(ys))  # 4
    assert len(ys) == 4
    assert ys[3] == 16

    # --- map over two lists, stopping at the shortest ---
    list[int64] zs = map(add, [1, 2, 3], [10, 20, 30, 40])
    print(zs)  # [11, 22, 33]
    print(len(zs))  # 3
    assert len(zs) == 3

    # --- filter with a predicate (element type preserved) ---
    list[int64] evens = filter(is_even, [1, 2, 3, 4, 5, 6])
    print(evens)  # [2, 4, 6]
    assert len(evens) == 3
    assert evens[0] == 2

    # --- composition: sum(map(...)) and for over filter(...) ---
    print(sum(map(square, [1, 2, 3])))  # 14
    assert sum(map(square, [1, 2, 3])) == 14
    int64 total = 0
    for e in filter(is_even, [10, 11, 12, 13]):
        total = total + e
    print(total)  # 22
    assert total == 22

    # --- nested: filter the mapped values ---
    list[int64] big_evens = filter(is_even, map(square, [1, 2, 3, 4]))
    print(big_evens)  # [4, 16]
    assert len(big_evens) == 2

    # --- empty input ---
    list[int64] none = []
    list[int64] em = map(square, none)
    list[int64] ef = filter(is_even, none)
    print(len(em))  # 0
    print(len(ef))  # 0
    assert len(em) == 0
    assert len(ef) == 0

# === case: slice_assign ===
# Golden fixture: sliced assignment `xs[lo:hi:step] = ys` (#1005, D-0030).
#
# A step-1 slice splices (same-length replace, shrink, grow, pure insert, full
# `[:]` replace); an extended slice (step != 1) assigns element-wise and raises
# ValueError on a length mismatch. Pointer elements (str) splice like any other.
def c18_main():
    auto a = [1, 2, 3, 4, 5]
    a[1:3] = [20, 30]  # same length -> [1, 20, 30, 4, 5]
    print(a[1])  # 20
    print(len(a))  # 5
    a[1:3] = [9]  # shrink -> [1, 9, 4, 5]
    print(len(a))  # 4
    print(a[2])  # 4
    a[1:1] = [7, 8]  # pure insert at 1 -> [1, 7, 8, 9, 4, 5]
    print(len(a))  # 6
    print(a[1])  # 7
    print(a[2])  # 8
    a[:] = [100, 200]  # full replace -> [100, 200]
    print(len(a))  # 2
    print(a[0])  # 100

    auto b = [0, 1, 2, 3, 4, 5]
    b[0:6:2] = [10, 12, 14]  # extended slice, indices 0/2/4 -> [10, 1, 12, 3, 14, 5]
    print(b[0])  # 10
    print(b[2])  # 12
    print(b[4])  # 14
    print(b[1])  # 1

    auto s = ["a", "b", "c"]
    s[1:2] = ["x", "y"]  # grow with pointer elements -> [a, x, y, c]
    print(s[1])  # x
    print(s[2])  # y
    print(len(s))  # 4

    auto c = [1, 2, 3, 4]
    try:
        c[0:4:2] = [9]  # 2 targets, 1 value -> ValueError
        print("no-raise")
    except ValueError:
        print("caught")  # caught

# === case: sort_catchable_1598 ===
# Golden fixture: list.sort / sorted are catchable (#1598). A scratch-allocation
# failure inside `zap_list_sort_by` now raises a catchable `MemoryError` instead
# of aborting, so both public entry points carry an unwind edge inside a `try`.
#
# A healthy host never fails the scratch malloc, so this fixture cannot drive the
# allocation-failure leg itself (that is exercised by the host ZIR invoke tests
# in crates/ir/src/lib.rs and, end to end, only by an LLVM build with injected
# faults). What it DOES lock is the in-repo-observable half of the fix: a sort
# placed inside `try/except MemoryError` still runs normally, the handler is not
# taken on success, the result is correct, and — the acceptance criterion's
# success side — the same list sorts again to the same order (re-sortable, never
# left in a half-moved state). Intent documentation / regression wall.

def ident(int64 x) -> int64:
    return x

def join_ints(list[int64] xs) -> str:
    auto out = ""
    auto first = True
    for x in xs:
        if first:
            out = out + str(x)
            first = False
        else:
            out = out + "," + str(x)
    return out

def c19_main():
    # The exact reproduction from the issue: an in-place sort with a key inside a
    # MemoryError handler. On a healthy host it just sorts; the except clause is
    # never entered.
    list[int64] xs = [3, 2, 1]
    auto caught = False
    try:
        xs.sort(key=ident)
    except MemoryError:
        caught = True
    print(join_ints(xs))  # 1,2,3
    print(caught)  # False

    # Re-sortable: sorting the already-sorted list again is a no-op in value and
    # leaves it well-formed (the failure path would have freed its scratch and
    # left the input untouched, so a retry is always safe).
    try:
        xs.sort()
    except MemoryError:
        caught = True
    print(join_ints(xs))  # 1,2,3

    # sorted(...) inside a try takes the same catchable path and returns a new,
    # correctly ordered list while leaving its input alone.
    list[int64] src = [5, 4, 3, 2, 1]
    list[int64] ys = []
    try:
        ys = sorted(src)
    except MemoryError:
        caught = True
    print(join_ints(ys))  # 1,2,3,4,5
    print(join_ints(src))  # 5,4,3,2,1

    # Empty and singleton inputs stay on the same path (n < 2 returns before any
    # scratch allocation) and never raise.
    list[int64] none = []
    try:
        none.sort()
        print(len(sorted(none)))  # 0
    except MemoryError:
        caught = True
    list[int64] one = [7]
    try:
        one.sort()
    except MemoryError:
        caught = True
    print(join_ints(one))  # 7

    print(caught)  # False
    print("sort_catchable_1598: PASS")

# === case: stack_struct_ptr_evac ===
# GC move-safety for a stack-promoted POINTER-BEARING struct (#1081). `h` is a
# non-escaping reference struct with a `str` field, so escape analysis places it
# in a STACK slot (no heap `StructNew`) and — because it still holds an outgoing
# heap pointer — registers an aggregate-root `(base, desc)` pair (the #586
# by-value-spill mechanism) rather than a direct root, so the collector traces
# its interior pointer field in place. `h` is then held live across several
# evacuating collections that relocate its `data` buffer out of the sparse blocks
# the churn leaves behind. The aggregate root MUST rewrite `h.data` in place on
# each move, so reading it back yields the exact original bytes; a missed or stale
# rewrite would print garbage or crash. The scalar `tag` field confirms the
# non-pointer part of the stack slot is undisturbed. Deterministic stdout, no
# heap-byte assertions — identical under the moving Immix collector and the
# non-moving Boehm oracle. (That `h` is actually stack-promoted here is pinned by
# the `escape_promotes_pointer_bearing_reference_struct` IR test; this golden
# exercises the resulting aggregate-root tracing end to end under `gc-immix`.)
struct Holder:
    str data
    int64 tag

def itos(int64 n) -> str:
    if n == 0:
        return "0"
    list[str] digits = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
    auto s = ""
    auto x = n
    while x > 0:
        s = digits[x % 10] + s
        x = x // 10
    return s

def c20_main():
    # `data` is a fresh runtime concat (a movable heap ZapStr), reachable ONLY
    # through the stack-resident `h` — so if the aggregate root fails to trace it,
    # the buffer is reclaimed and the read below sees freed memory.
    auto h = Holder(data="payload-" + itos(42), tag=7)
    # Churn short-lived garbage and force collections so the block holding
    # h.data's buffer goes sparse and is selected for evacuation while `h` stays
    # reachable on the stack.
    for r in range(0, 6):
        for j in range(0, 20000):
            auto g = "trash-" + itos(j)
        gc.collect()
    print(h.data)
    print(h.tag)

# === case: starred_call_args ===
# Golden fixture: starred call arguments `f(*args, **kwargs)` (#597). A `*expr`
# unpacks a list/tuple into positional arguments and a `**expr` unpacks a
# `dict[str, V]` into keyword arguments; both build on the existing variadic /
# `**kwargs` infrastructure. Covers: spreading a list into a variadic, mixing a
# leading positional with a `*` spread, expanding a statically-sized tuple into
# fixed parameters, spreading a dict into a `**kwargs` collector, and the
# forwarding idiom `inner(*args, **kwargs)`. Sums are order-independent.
def sum_all(int64... nums) -> int64:
    auto t = 0
    for n in nums:
        t = t + n
    return t


def dist(int64 x, int64 y) -> int64:
    return x * x + y * y


def tally(int64 base, int64 **counts) -> int64:
    auto total = base
    for k in counts.keys():
        total = total + counts[k]
    return total


def forward(int64... args, int64 **opts) -> int64:
    return sum_all(*args) + tally(0, **opts)


def c21_main():
    auto xs = [1, 2, 3, 4]
    print(sum_all(*xs))
    print(sum_all(10, *xs))
    auto p = (3, 4)
    print(dist(*p))
    auto d = {"k": 7, "m": 3}
    print(tally(100, **d))
    print(forward(1, 2, 3, p=10, q=20))

# === case: tuple_dict_key ===
# Golden fixture: tuples as dict keys (#680, D-0049). A tuple of hashable
# elements is itself hashable (CPython parity): it lowers as a value-struct
# aggregate and routes through the function-pointer key path with a synthesized
# structural `__hash__`/`__eq__` over the element layout. Exercises literal
# construction, get, insert, structural-equality overwrite (a freshly built
# equal tuple hits the same slot), `len`, and `in` — for (int,int), (int,str),
# nested ((int,int),int), (bool,int), and (enum,int) key layouts.
enum Color:
    RED
    GREEN
    BLUE

def c22_main():
    # (int64, int64) keys: get, overwrite by structural equality, len, in.
    auto d = {(1, 2): 10, (3, 4): 20}
    print(len(d))  # 2
    print(d[1, 2])  # 10
    print(d[3, 4])  # 20
    d[1, 2] = 11  # structural key already present -> overwrite
    print(d[1, 2])  # 11
    print(len(d))  # 2  (no new key)
    d[5, 6] = 30  # new key -> insert
    print(len(d))  # 3
    auto k = (1, 2)  # a separately-built equal tuple finds the slot
    print(d[k])  # 11
    if (3, 4) in d:
        print(1)  # 1
    else:
        print(0)
    if (9, 9) in d:
        print(1)
    else:
        print(0)  # 0

    # (int64, str) keys: a str element is compared by value (zap_str_eq).
    auto ds = {(1, "a"): 100, (2, "b"): 200}
    print(len(ds))  # 2
    print(ds[1, "a"])  # 100
    ds[1, "a"] = 101  # structural overwrite
    print(len(ds))  # 2
    print(ds[1, "a"])  # 101
    if (2, "b") in ds:
        print(1)  # 1
    else:
        print(0)
    if (3, "c") in ds:
        print(1)
    else:
        print(0)  # 0

    # Nested tuple keys ((int64,int64), int64): hashed/compared recursively.
    auto dn = {((1, 2), 3): 7, ((1, 2), 4): 8}
    print(len(dn))  # 2
    print(dn[(1, 2), 3])  # 7
    print(dn[(1, 2), 4])  # 8
    if ((1, 2), 3) in dn:
        print(1)  # 1
    else:
        print(0)
    if ((9, 9), 3) in dn:
        print(1)
    else:
        print(0)  # 0

    # (bool, int64) keys.
    auto db = {(True, 1): 5, (False, 1): 6}
    print(db[True, 1])  # 5
    print(db[False, 1])  # 6
    if (True, 1) in db:
        print(1)  # 1
    else:
        print(0)

    # (enum, int64) keys: enum discriminant hashed as an integer word.
    auto dc = {(Color.RED, 1): 50, (Color.BLUE, 1): 60}
    print(dc[Color.RED, 1])  # 50
    print(dc[Color.BLUE, 1])  # 60
    if (Color.GREEN, 1) in dc:
        print(1)
    else:
        print(0)  # 0

def main():
    print("== case: assoc_functions ==")
    c0_main()
    print("== case: bisect ==")
    c1_main()
    print("== case: bisect_generic ==")
    c2_main()
    print("== case: bisect_kwargs ==")
    c3_main()
    print("== case: bytearray_aliasing ==")
    c4_main()
    print("== case: bytearray_basics ==")
    c5_main()
    print("== case: bytearray_errors ==")
    c6_main()
    print("== case: collection_ordering ==")
    c7_main()
    print("== case: collection_structural_eq ==")
    c8_main()
    print("== case: comp_multi_clause ==")
    c9_main()
    print("== case: comp_struct_filter ==")
    c10_main()
    print("== case: comp_user ==")
    c11_main()
    print("== case: container_repr_nested_tuple ==")
    c12_main()
    print("== case: container_truthiness ==")
    c13_main()
    print("== case: genexpr_lazy ==")
    c14_main()
    print("== case: grouped_import ==")
    c15_main()
    print("== case: index_infer_optional ==")
    c16_main()
    print("== case: map_filter_builtin ==")
    c17_main()
    print("== case: slice_assign ==")
    c18_main()
    print("== case: sort_catchable_1598 ==")
    c19_main()
    print("== case: stack_struct_ptr_evac ==")
    c20_main()
    print("== case: starred_call_args ==")
    c21_main()
    print("== case: tuple_dict_key ==")
    c22_main()
