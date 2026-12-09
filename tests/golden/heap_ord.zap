# Golden fixture: `heap[T]` holding an ordered `value struct` (zaplang-io/zap#2338).
# An element type that provides a three-way `__cmp__` — via `@derive(Ord)` or
# hand-written (D-0047) — is now a valid heap element, dispatching to that
# `__cmp__` like the `< <= > >=` operators, `sort`/`min`/`max` (#2329), and
# CPython's `heapq`. Before #2338 the heap word-compared the raw element and
# rejected every struct at lowering.
#
# This proves the RUNTIME ordering (a `zap ir` dump proves only that it lowers):
# every pop/peek prints its element, so a regression in the comparator heap shows
# as a stdout diff. Covered: a `@derive(Ord)` min-heap (push out of order, peek,
# pop smallest-first), a max-heap via `cmp="max"`, O(n) heapify `heap[Pt](xs)`,
# `replace`/`pushpop`, `heap.nlargest`/`nsmallest` over a `list[Pt]` with no
# `key=`, and a hand-written `__cmp__` heap. Negative cases (an unordered value
# struct errors with "@derive(Ord)" and unordered tuple fields name their
# type) are host lowering tests in `crates/ir/tests/heap_ord_dispatch_2338.rs`.

@derive(Ord)
value struct Pt:
    int64 x
    int64 y


# A hand-written three-way `__cmp__`; the comparator path is not special to
# `@derive`.
value struct Money:
    int64 cents

    def __cmp__(self, Money other) -> int64:
        if self.cents < other.cents:
            return -1
        if self.cents > other.cents:
            return 1
        return 0


def one(Pt p) -> str:
    return "(" + str(p.x) + "," + str(p.y) + ")"


def pts(list[Pt] xs) -> str:
    auto out = ""
    for p in xs:
        out = out + one(p)
    return out


value struct CollectingHeapWord:
    str text

    def __cmp__(self, CollectingHeapWord other) -> int64:
        gc.collect()
        if self.text < other.text:
            return -1
        if self.text > other.text:
            return 1
        return 0

    def __eq__(self, CollectingHeapWord other) -> bool:
        gc.collect()
        return self.text == other.text


def collectable_heap_words() -> list[CollectingHeapWord]:
    list[CollectingHeapWord] survivors = []
    # Keep a sparse set of dynamically allocated strings alive so Immix can
    # evacuate their blocks when the heap callbacks force a collection.
    for i in range(4096):
        auto text = "word-" + str(i)
        if i % 1024 == 0:
            survivors.append(CollectingHeapWord(text=text))
    return survivors


def collecting_heap_key(str text) -> CollectingHeapWord:
    return CollectingHeapWord(text=text + "-key")


def collect_inside_heap_callbacks():
    auto words = collectable_heap_words()
    auto h = heap[int64, CollectingHeapWord]()
    h.push((0, words[3]))
    # Equal first fields force the tuple comparator to call the nested struct.
    h.extend([(0, words[2]), (0, words[0]), (0, words[1])])
    assert h.peek()[1].text == "word-0"

    # The needle matches after a failed comparison with the root.
    auto needle = (0, CollectingHeapWord(text="word-" + str(1024)))
    assert needle in h
    h.remove(needle)
    assert needle not in h
    assert h.pop()[1].text == "word-0"
    assert h.pop()[1].text == "word-2048"
    assert h.pop()[1].text == "word-3072"

    auto labels = [words[3].text, words[1].text, words[2].text, words[0].text]
    assert heap.nsmallest(3, labels, key=collecting_heap_key) == ["word-0", "word-1024", "word-2048"]
    assert heap.nlargest(3, labels, key=collecting_heap_key) == ["word-3072", "word-2048", "word-1024"]


def main():
    # --- @derive(Ord) min-heap: pops emerge smallest-first by (x, y) --------
    auto h = heap[Pt]()
    h.push(Pt(x=5, y=0))
    h.push(Pt(x=1, y=9))
    h.push(Pt(x=3, y=0))
    h.push(Pt(x=1, y=0))
    h.push(Pt(x=4, y=0))
    print(str(len(h)))  # 5
    print(one(h.peek()))  # (1,0)  (min stays in the heap)
    print(one(h.pop()))  # (1,0)
    print(one(h.pop()))  # (1,9)  (same x, larger y)
    print(one(h.pop()))  # (3,0)
    print(str(len(h)))  # 2

    # --- max-heap via cmp="max": pops emerge largest-first ------------------
    auto mx = heap[Pt](cmp="max")
    mx.push(Pt(x=1, y=0))
    mx.push(Pt(x=5, y=0))
    mx.push(Pt(x=3, y=0))
    print(one(mx.pop()))  # (5,0)
    print(one(mx.pop()))  # (3,0)
    print(one(mx.pop()))  # (1,0)

    # --- O(n) heapify from a list -------------------------------------------
    auto hh = heap[Pt]([Pt(x=3, y=0), Pt(x=1, y=0), Pt(x=2, y=0)])
    print(one(hh.pop()))  # (1,0)
    print(one(hh.pop()))  # (2,0)
    print(one(hh.pop()))  # (3,0)

    # --- replace / pushpop --------------------------------------------------
    auto r = heap[Pt]([Pt(x=2, y=0)])
    auto old = r.replace(Pt(x=5, y=0))  # pop root (2,0), push (5,0)
    print(one(old))  # (2,0)
    print(one(r.peek()))  # (5,0)
    auto pp = r.pushpop(Pt(x=1, y=0))  # push (1,0), then pop min -> (1,0)
    print(one(pp))  # (1,0)
    print(one(r.peek()))  # (5,0)

    # --- nlargest / nsmallest over a list[Pt] (no key=) ---------------------
    list[Pt] xs = [Pt(x=2, y=0), Pt(x=1, y=9), Pt(x=3, y=0), Pt(x=1, y=0)]
    print(pts(heap.nlargest(2, xs)))  # (3,0)(2,0)
    print(pts(heap.nsmallest(2, xs)))  # (1,0)(1,9)

    # --- hand-written __cmp__ heap ------------------------------------------
    auto mh = heap[Money]()
    mh.push(Money(cents=30))
    mh.push(Money(cents=10))
    mh.push(Money(cents=20))
    print(str(mh.pop().cents))  # 10
    print(str(mh.pop().cents))  # 20
    print(str(mh.pop().cents))  # 30
    collect_inside_heap_callbacks()
