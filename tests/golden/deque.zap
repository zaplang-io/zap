# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: deque_basic ===
# Golden fixture: deque both-end ops as a generic collection type (#983).
#
# append/appendleft push at the two ends; pop/popleft remove from them; get(i)
# indexes from the left (0 == leftmost). `deque[int64]()` is the generic
# constructor; the old int64-only `deque.new()` module API is gone (D-0208).
def c0_main():
    auto d = deque[int64]()
    d.append(1)
    d.append(2)
    d.appendleft(0)
    # d == [0, 1, 2]
    print(len(d))
    print(d[0])
    print(d[2])
    print(d.popleft())
    print(d.pop())
    print(len(d))
    print(d.get(0))
    d.appendleft(9)
    d.append(8)
    # d == [9, 1, 8]
    print(d.popleft())
    print(d.pop())
    print(d.pop())
    print(len(d))

# === case: deque_generic_body ===
# Golden fixture: a collection constructor over a type parameter (#983, #1013).
#
# `deque[T]()` / `oset[T]()` inside a generic body must monomorphise to the
# concrete element type per instantiation — the same mechanism that makes
# `list[T]()` work (#1013) — so a single generic helper serves int64 and str.
def seen[T](T a, T b, T c) -> int64:
    auto d = deque[T]()
    d.append(a)
    d.appendleft(b)
    auto s = oset[T]()
    s.add(a)
    s.add(b)
    s.add(c)
    s.add(a)
    return len(d) * 100 + len(s)

def c1_main():
    print(seen[int64](1, 2, 1))
    print(seen[str]("x", "y", "z"))

# === case: deque_maxlen ===
# Golden fixture: bounded deque (maxlen ring) as a generic collection (#983).
#
# `deque[T](maxlen=n)` is a fixed n-slot ring: once full, append drops the
# leftmost element and appendleft drops the rightmost (Python's maxlen
# semantics). Replaces the old int64-only `deque.bounded(n)` module API (D-0208).
def c2_main():
    auto d = deque[int64](maxlen=3)
    d.append(1)
    d.append(2)
    d.append(3)
    print(len(d))
    d.append(4)
    # full: 1 dropped -> [2, 3, 4]
    print(d.get(0))
    print(d.get(2))
    print(len(d))
    d.appendleft(0)
    # full: 4 dropped -> [0, 2, 3]
    print(d.get(0))
    print(d.get(2))
    print(len(d))

# === case: deque_str ===
# Golden fixture: a deque of strings + iteration + bounded eviction (#983).
#
# The re-skinned `deque[T]` is generic over its element type, so a `deque[str]`
# stores pointer (string) elements — GC-traced via the ZAP_TD_DEQUE arm — and
# `for x in d` walks a left-to-right snapshot. Bounded eviction works for any T.
def c3_main():
    auto d = deque[str]()
    d.append("b")
    d.append("c")
    d.appendleft("a")
    # d == [a, b, c]
    print(len(d))
    print(d.get(0))
    print(d.get(2))
    for x in d:
        print(x)
    print(d.popleft())
    print(d.pop())
    print(len(d))
    d.clear()
    print(len(d))
    # bounded: a 2-slot ring evicts the far end on overflow
    auto q = deque[str](maxlen=2)
    q.append("x")
    q.append("y")
    q.append("z")
    # full: "x" dropped -> [y, z]
    print(q.get(0))
    print(q.get(1))
    print(len(q))

def store_tuple(deque[(int64, str)] items, (int64, str) item, bool at_front):
    if at_front:
        items.appendleft(item)
    else:
        items.append(item)

def insert_tuple(deque[(int64, str)] items, (int64, str) item):
    items.insert(1, item)

def check_tuple_items():
    auto items = deque[int64, str](maxlen=3)
    store_tuple(items, (3, str(30)), False)
    store_tuple(items, (1, str(10)), True)
    insert_tuple(items, (2, str(20)))
    gc.collect()
    assert items.get(1) == (2, "20")
    assert items[2] == (3, "30")
    int64 sum = 0
    for entry in items:
        sum += entry[0]
    assert sum == 6
    try:
        insert_tuple(items, (9, "overflow"))
        assert False
    except IndexError:
        pass
    assert items.popleft() == (1, "10")
    assert items.pop() == (3, "30")
    assert items.pop() == (2, "20")
    try:
        items.get(0)
        assert False
    except IndexError:
        pass

def main():
    print("== case: deque_basic ==")
    c0_main()
    print("== case: deque_generic_body ==")
    c1_main()
    print("== case: deque_maxlen ==")
    c2_main()
    print("== case: deque_str ==")
    c3_main()
    check_tuple_items()
    check_deque_index_and_repr()
    check_deque_element_types()
    check_extended_deque()
    check_in_place_operators()
    check_ring_survives_evacuation()

def check_deque_index_and_repr():
    auto d = deque[str](maxlen=2)
    d.append("old")
    d.append("a")
    d.append("b")
    assert d[-1] == "b"
    assert d.get(-2) == "a"
    assert repr(d) == "deque(['a', 'b'], maxlen=2)"
    assert str(d) == f"{d}"
    assert repr(deque[str]()) == "deque([])"
    assert repr(deque[str](maxlen=0)) == "deque([], maxlen=0)"
    print(d)
    try:
        d.get(-3)
        assert False
    except IndexError:
        pass
    try:
        auto bad = deque[int64](maxlen=-1)
        assert False
    except ValueError:
        pass

struct DequePayload:
    str name

value struct DequeValue:
    str name

def enqueue_payloads(
    deque[DequePayload] refs,
    deque[DequeValue] values,
    deque[list[str]] lists,
    deque[Optional[int64]] options,
):
    refs.append(DequePayload(name=str(17)))
    DequeValue value = DequeValue(name=str(23))
    values.append(value)
    lists.append([str(31)])
    options.append(35)
    options.appendleft(None)

def check_deque_element_types():
    auto refs = deque[DequePayload]()
    auto values = deque[DequeValue]()
    auto lists = deque[list[str]]()
    auto options = deque[Optional[int64]]()
    enqueue_payloads(refs, values, lists, options)
    gc.collect()
    assert refs[0].name == "17"
    assert values.pop().name == "23"
    assert lists.get(0)[0] == "31"
    assert options.popleft().is_none()
    assert options.popleft().unwrap_or(0) == 35
    auto flags = deque[bool]()
    flags.append(True)
    flags.append(flags[0])
    assert flags.pop() and flags.pop()

def check_extended_deque():
    deque[int64] q = deque()
    assert q.maxlen.is_none()
    q.extend(range(3))
    q.extendleft([3, 4])
    assert list(q) == [4, 3, 0, 1, 2]
    q.rotate()
    assert list(q) == [2, 4, 3, 0, 1]
    q.rotate(-6)
    q.reverse()
    assert list(q) == [2, 1, 0, 3, 4]
    assert 3 in q and 8 not in q
    assert q.index(3, -3, -1) == 3
    q[-1] = 3
    assert q.count(3) == 2
    q.remove(3)
    assert list(q) == [2, 1, 0, 3]
    del q[-1]
    assert list(q) == [2, 1, 0]
    assert sum(q) == 3 and min(q) == 0 and max(q) == 2
    assert sorted(q) == [0, 1, 2] and reversed(q) == [0, 1, 2]

    auto bounded = deque([1, 2, 3], maxlen=2)
    assert bounded.maxlen.unwrap_or(-1) == 2
    assert list(bounded) == [2, 3]
    assert list(bounded + deque([4])) == [3, 4]
    assert list(3 * bounded) == [2, 3]
    assert list(bounded * 0) == []
    auto copied = bounded.copy()
    copied.extend(copied)
    copied.extendleft([4, 5, 6])
    assert list(copied) == [6, 5]
    assert list(bounded) == [2, 3]
    try:
        bounded[4] = 99
        assert False
    except IndexError:
        pass
    try:
        del bounded[-3]
        assert False
    except IndexError:
        pass
    try:
        q.remove(99)
        assert False
    except ValueError:
        pass
    try:
        q.index(2, 1)
        assert False
    except ValueError:
        pass

struct DequeHolder:
    deque[int64] items

def check_in_place_operators():
    # `+=` / `*=` mutate the deque itself (CPython `__iadd__` / `__imul__`), so
    # every alias sees the change, and `+=` takes any iterable.
    auto q = deque[int64]()
    auto alias = q
    q += [1, 2]
    q += deque([3])
    q += range(4, 6)
    assert list(alias) == [1, 2, 3, 4, 5]
    q += q
    assert list(alias) == [1, 2, 3, 4, 5, 1, 2, 3, 4, 5]
    q *= 0
    assert len(alias) == 0
    q.append(7)
    q *= 3
    assert list(alias) == [7, 7, 7]
    # Bounded: the bound survives and only the newest items stay.
    auto bounded = deque([1, 2], maxlen=3)
    auto view = bounded
    bounded += [3, 4]
    assert list(view) == [2, 3, 4]
    bounded *= 2
    assert list(view) == [2, 3, 4] and view.maxlen.unwrap_or(-1) == 3
    # Field and element targets take the same in-place path.
    DequeHolder holder = DequeHolder(items=deque[int64]())
    auto inner = holder.items
    holder.items += [9]
    holder.items *= 2
    list[deque[int64]] queues = [deque([1])]
    auto first = queues[0]
    queues[0] += [2]
    assert list(inner) == [9, 9] and list(first) == [1, 2]

def ring_label(int64 n) -> str:
    return "node-" + str(n)

def check_ring_survives_evacuation():
    # Pointer elements stored in a WRAPPED ring (head != 0) must be traced and
    # forwarded by the moving collector. Survivors are sparse among garbage, so
    # their blocks become evacuation candidates; several churn + collect rounds
    # move them while the deque is the only reference.
    auto names = deque[str](maxlen=64)
    auto payloads = deque[DequePayload]()
    auto pairs = deque[int64, str]()
    auto nested = deque[list[str]]()
    for i in range(0, 4000):
        auto label = ring_label(i)
        if i % 50 == 0:
            names.append(label)
            payloads.appendleft(DequePayload(name=label))
            pairs.append((i, label))
            nested.appendleft([label, ring_label(i + 1)])
    for i in range(0, 10):
        payloads.append(payloads.popleft())
        nested.appendleft(nested.pop())
    pairs.rotate(3)
    for r in range(0, 6):
        for j in range(0, 20000):
            auto trash = ring_label(j) + "-trash"
        gc.collect()
    assert len(names) == 64 and names[0] == ring_label(800) and names[-1] == ring_label(3950)
    int64 total = 0
    for entry in payloads:
        total += len(entry.name)
    assert len(payloads) == 80 and total > 0
    assert payloads[0].name == ring_label(3450)
    assert pairs[0] == (3850, ring_label(3850)) and pairs[3] == (0, ring_label(0))
    assert nested[0] == [ring_label(450), ring_label(451)]
    for item in pairs:
        assert item[1] == ring_label(item[0])
    for entry in nested:
        assert len(entry) == 2 and entry[0] != entry[1]
