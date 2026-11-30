# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 5 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: iter_builtins ===
# Golden fixture: idiomatic-loop built-ins any / all / reversed (#1285).
#
# `any`/`all` reduce a list[bool] to a bool (any([]) is False, all([]) is True).
# `reversed(xs)` returns a NEW list with the elements reversed, leaving `xs`
# unchanged, so it drops straight into a `for` loop.

def c0_main():
    auto flags = [True, False, True]
    print(any(flags))  # True
    print(all(flags))  # False
    print(any([False, False]))  # False
    print(all([True, True]))  # True
    print(any([]))  # False
    print(all([]))  # True

    auto nums = [1, 2, 3, 4]
    list[int64] r = reversed(nums)
    for x in r:
        print(x)  # 4, 3, 2, 1

    # The original list is unchanged.
    for y in nums:
        print(y)  # 1, 2, 3, 4

    # reversed drops into a for loop directly, over any element type.
    for s in reversed(["a", "b", "c"]):
        print(s)  # c, b, a

# === case: iter_next_builtin ===
# Golden fixture: explicit D-0048 iterator access — `iter()` / `next()` (#1382
# phase 2, RFC #1417). `iter(x)` obtains an iterator over a value that already
# satisfies the protocol (a generator, a generator expression, or a user type
# with `__iter__`/`__next__`) and is idempotent on an iterator; `next(it)` steps
# it, raising a catchable `StopIteration` at exhaustion, while `next(it, default)`
# returns the default and never raises. Both are built on the comma-ok
# `__next__ -> (T, bool)` internally, so the iteration hot path stays
# exception-free (the StopIteration is constructed only on an explicit `next(it)`
# past the end with no default). Reified per-container iterators (`iter([1,2])`)
# are #1382 phase 3; this fixture stays on protocol iterators.

def gen():
    yield 10
    yield 20
    yield 30

# A user type that is its own iterator: `__iter__ -> self`, comma-ok `__next__`.
struct Count:
    int64 i
    def __iter__(self) -> Count:
        return self
    def __next__(self) -> (int64, bool):
        auto cur = self.i
        if cur >= 3:
            return (0, False)
        self.i = cur + 1
        return (cur, True)

def c1_main():
    # --- iter()/next() over a generator ---
    auto it = iter(gen())
    print(next(it))  # 10
    print(next(it))  # 20
    print(next(it))  # 30
    # Exhausted: the default form returns the fallback and never raises.
    print(next(it, -1))  # -1
    print(next(it, -1))  # -1
    assert next(it, -1) == -1

    # --- next(it) past the end raises a catchable StopIteration ---
    auto it2 = iter(gen())
    print(next(it2))  # 10
    print(next(it2))  # 20
    print(next(it2))  # 30
    bool raised = False
    try:
        auto dead = next(it2)
        print(dead)  # (never reached)
    except StopIteration:
        raised = True
    print(raised)  # True
    assert raised

    # --- iter() is idempotent on an iterator (a live view, not a snapshot) ---
    auto g = gen()
    auto same = iter(g)
    print(next(same))  # 10
    print(next(g))  # 20   (same underlying iterator)
    assert next(g) == 30

    # --- a user iterator type, hand-stepped ---
    auto c = iter(Count(i=0))
    print(next(c))  # 0
    print(next(c))  # 1
    print(next(c))  # 2
    print(next(c, -9))  # -9  (exhausted -> default)
    assert next(c, -9) == -9

    # --- next() directly on a protocol iterator (no iter() needed) ---
    auto d = Count(i=0)
    print(next(d))  # 0
    print(next(d))  # 1

# === case: iter_reduce ===
# Golden fixture: iterable min/max (+ key=/default=), sum(start), enumerate, zip
# (#1299, #1302).

def klen(str s) -> int64:
    return len(s)

def c2_main():
    # Iterable min/max over an int list (exact integer compare).
    auto xs = [5, 2, 8, 1, 9]
    print(min(xs))  # 1
    print(max(xs))  # 9

    # Over a str list (lexicographic).
    auto ws = ["banana", "apple", "cherry"]
    print(min(ws))  # apple
    print(max(ws))  # cherry

    # key= projects each element to an orderable key; ties keep the first.
    print(min(ws, key=klen))  # apple
    print(max(ws, key=klen))  # banana

    # default= is returned for an empty list.
    print(min(list[int64](), default=-1))  # -1
    print(max(list[int64](), default=-1))  # -1

    # sum(xs, start) seeds the accumulator; stays exact for ints.
    print(sum([1, 2, 3], 100))  # 106
    print(sum([5], 100))  # 105

    # enumerate: index + element.
    for i, x in enumerate([10, 20, 30]):
        print(i)  # 0, 1, 2
        print(x)  # 10, 20, 30

    # enumerate with an explicit start.
    for j, y in enumerate([7, 8], 1):
        print(j)  # 1, 2

    # zip truncates to the shortest input.
    for a, b in zip([1, 2, 3], [100, 200]):
        print(a + b)  # 101, 202

# === case: iter_reified_containers ===
# Golden fixture: reified per-container iterators — iter() / next() over a
# built-in container (#1382 phase 3). `iter(c)` now returns a precise reified
# iterator (a typed synthesized generator) instead of the phase-2 error, carrying
# the container's exact element type, so `next(iter(xs))` is the exact `T` and
# `for` / `next` / `next(it, default)` all work. The element type matches `for`'s:
# list → T, str → char, bytes/range → int64, dict → key, set → element. Order is
# deterministic only for sequences; the dict/set cases below use a single element.

def c3_main():
    # --- list: hand-stepping + default at exhaustion ---
    auto li = iter([10, 20, 30])
    print(next(li))  # 10
    print(next(li))  # 20
    print(next(li, -1))  # 30
    print(next(li, -1))  # -1  (exhausted -> default)
    assert next(li, -1) == -1

    # --- for over iter(list), and the exact element type feeds arithmetic ---
    int64 total = 0
    for x in iter([1, 2, 3, 4]):
        total = total + x
    print(total)  # 10
    int64 first = next(iter([7, 8, 9]))
    print(first + 1)  # 8
    assert first == 7

    # --- str -> char (via ord for an unambiguous int) ---
    auto si = iter("ab")
    print(ord(next(si)))  # 97
    print(ord(next(si)))  # 98

    # --- bytes -> int64 (raw byte values) ---
    auto bi = iter(b"AB")
    print(next(bi))  # 65
    print(next(bi))  # 66

    # --- range -> int64 ---
    auto ri = iter(range(3))
    print(next(ri))  # 0
    print(next(ri))  # 1
    print(next(ri))  # 2

    # --- next(it) past the end raises a catchable StopIteration ---
    auto e = iter([42])
    print(next(e))  # 42
    bool raised = False
    try:
        auto dead = next(e)
        print(dead)  # (never reached)
    except StopIteration:
        raised = True
    print(raised)  # True
    assert raised

    # --- dict iterates keys; single entry keeps it deterministic ---
    dict[str, int64] d = {"only": 5}
    print(next(iter(d)))  # only

    # --- set element; single element keeps it deterministic ---
    set[int64] s = set([7])
    print(next(iter(s)))  # 7

# === case: iter_reified_more_containers ===
# Golden fixture: reified iterators across the remaining container kinds — heap /
# deque / oset / tuple[T] (#1382 phase 4, completing the per-container coverage of
# phase 3's list/set/dict/str/bytes/range). `iter(c)` returns a precise reified
# iterator that yields the same elements, in the same order, as `for x in c`:
# heap → priority (min-first) order, deque → left-to-right, oset → insertion
# order, tuple[T] → construction order. `next(iter(c))` is the exact element type.

def c4_main():
    # --- heap[int64]: priority (min-first) order, non-draining ---
    auto h = heap[int64]()
    h.push(5)
    h.push(1)
    h.push(3)
    print(next(iter(h)))  # 1   (smallest first)
    int64 hsum = 0
    for x in iter(h):
        hsum = hsum + x
    print(hsum)  # 9   (1 + 3 + 5; iteration does not drain)
    assert hsum == 9
    assert len(h) == 3

    # --- deque[int64]: left-to-right ---
    auto dq = deque[int64]()
    dq.append(10)
    dq.append(20)
    dq.append(30)
    auto di = iter(dq)
    print(next(di))  # 10
    print(next(di))  # 20
    print(next(di))  # 30
    print(next(di, -1))  # -1  (exhausted -> default)
    assert next(di, -1) == -1

    # --- oset[int64]: insertion order, duplicates ignored ---
    auto os = oset[int64]()
    os.add(7)
    os.add(3)
    os.add(7)
    os.add(5)
    auto oi = iter(os)
    print(next(oi))  # 7
    print(next(oi))  # 3
    print(next(oi))  # 5

    # --- tuple[int64]: construction order ---
    auto t = tuple([100, 200])
    auto ti = iter(t)
    print(next(ti))  # 100
    print(next(ti))  # 200
    int64 tfirst = next(iter(tuple([42, 43])))
    print(tfirst)  # 42
    assert tfirst == 42

    # --- StopIteration past the end of a reified container iterator ---
    auto e = iter(deque[int64]())
    bool raised = False
    try:
        auto dead = next(e)
        print(dead)  # (never reached)
    except StopIteration:
        raised = True
    print(raised)  # True
    assert raised

def main():
    print("== case: iter_builtins ==")
    c0_main()
    print("== case: iter_next_builtin ==")
    c1_main()
    print("== case: iter_reduce ==")
    c2_main()
    print("== case: iter_reified_containers ==")
    c3_main()
    print("== case: iter_reified_more_containers ==")
    c4_main()
