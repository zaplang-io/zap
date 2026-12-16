# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): the runtime-visible
# fixes of the fifth concurrent-epic PR (#2068), one compile+link+run cycle.
# Banner `== case: <stem> ==` localizes a diff. Set iteration order is
# unspecified (#1066), so every set is printed through `sorted(...)`.
import gc

# === case: generic_iface_value_2484 ===
# A generic interface used as a value type gets its own dispatch table per
# instantiation, so a method typed by the interface's type parameter is called
# with the real argument / return representation (int64, str, float64, a
# tuple of several parameters with defaults and keywords).

interface C0Sink[E]:
    def put(self, E v) -> int64

interface C0Source[E]:
    def get(self) -> E

interface C0Store[K, V]:
    def set(self, K k, V v, int64 times = 1) -> V
    def first(self) -> Optional[V]

struct C0IntSink:
    int64 base

    def put(self, int64 v) -> int64:
        return self.base + v

struct C0StrSink:
    def put(self, str v) -> int64:
        return len(v)

struct C0FloatSink:
    def put(self, float64 v) -> int64:
        return int64(v * 10.0)

struct C0FloatSrc:
    float64 x

    def get(self) -> float64:
        return self.x

struct C0StrSrc:
    str s

    def get(self) -> str:
        return self.s

struct C0Mem:
    dict[str, float64] d

    def set(self, str k, float64 v, int64 times = 1) -> float64:
        self.d[k] = v * float64(times)
        return self.d[k]

    def first(self) -> Optional[float64]:
        if "a" in self.d:
            return self.d["a"]
        return None

struct C0Holder:
    C0Sink[int64] sink

struct C0Wrap[T]:
    C0Sink[T] s

    def go(self, T v) -> int64:
        return self.s.put(v)

def c0_feed(C0Sink[int64] s, int64 n) -> int64:
    return s.put(n)

def c0_bounded[X: C0Sink[int64]](X s) -> int64:
    return s.put(1)

def c0_make() -> C0Source[float64]:
    return C0FloatSrc(2.5)

def c0_main():
    C0Sink[int64] s = C0IntSink(1)
    C0Sink[str] t = C0StrSink()
    C0Sink[float64] f = C0FloatSink()
    print(s.put(1), t.put("abc"), f.put(2.5))
    print(c0_feed(s, 41), c0_bounded(C0IntSink(5)))
    C0Source[float64] src = C0FloatSrc(1.5)
    print(src.get() + 1.0, c0_make().get())
    C0Source[str] ss = C0StrSrc("hello")
    print(ss.get() + "!")
    C0Store[str, float64] st = C0Mem({})
    print(st.set("a", 2.0), st.set("b", 1.5, times=4), st.set(v=1.0, k="c"))
    Optional[float64] fr = st.first()
    print(fr)
    list[C0Sink[int64]] sinks = [C0IntSink(10), C0IntSink(20)]
    for k in sinks:
        print(k.put(5))
    C0Holder h = C0Holder(C0IntSink(100))
    print(h.sink.put(1))
    C0Wrap[int64] w = C0Wrap[int64](C0IntSink(3))
    print(w.go(4))
    # A collection keeps the values reachable across a collection.
    gc.collect()
    print(sinks[1].put(1), h.sink.put(2))

# === case: set_display_optional_2486 ===
# A set display that mixes None with values is a set[Optional[T]] in an
# Optional context, like the list display: None is the tagged none and a bare
# value is wrapped in Some before it is hashed.

def c1_count(set[Optional[int64]] s) -> int64:
    return len(s)

def c1_make() -> set[Optional[int64]]:
    return {None, 3, 3}

def c1_main():
    list[Optional[int64]] xs = [None, 1]
    set[Optional[int64]] os = {None, 1}
    print(len(xs), len(os))
    print(None in os, 1 in os, 2 in os)
    set[Optional[int64]] dup = {1, None, 1, None}
    print(len(dup))
    set[Optional[int64]] only = {None}
    print(len(only), None in only, 0 in only)
    set[Optional[str]] names = {"a", None, "b"}
    print(len(names), None in names, "a" in names, "c" in names)
    print(c1_count({None, 2}), len(c1_make()))
    os.discard(None)
    print(len(os), None in os)
    os = {None, 5}
    print(len(os), 5 in os)

# === case: set_operators_2487 ===
# Python's set operators: | & - ^ build a fresh set; |= &= -= ^= mutate the
# left set in place (an alias sees the change). Self-aliased forms are
# well-defined.

@derive(Hash, Eq)
struct C2P:
    int64 x

def c2_main():
    set[int64] a = {1, 2, 3}
    set[int64] b = {2, 3, 4}
    print(sorted(a | b), sorted(a & b), sorted(a - b), sorted(b - a), sorted(a ^ b))
    print(sorted(a), sorted(b))
    print(sorted(a | {9}), sorted({0} & a), sorted(a | b & a - b ^ a))
    set[int64] c = a
    a |= b
    print(sorted(a), sorted(c), a is c)
    a &= {2, 3, 4, 7}
    print(sorted(c))
    a -= {3}
    print(sorted(c))
    a ^= {4, 5}
    print(sorted(c))
    set[int64] self_set = {1, 2}
    self_set |= self_set
    print(sorted(self_set))
    self_set ^= self_set
    print(len(self_set))
    set[int64] again = {1, 2}
    again -= again
    print(len(again))
    set[int64] keep = {1, 2}
    keep &= keep
    print(sorted(keep))
    set[str] s = {"x", "y"}
    set[str] t = {"y", "z"}
    print(sorted(s | t), sorted(s & t), sorted(s - t), sorted(s ^ t))
    set[C2P] p = {C2P(1), C2P(2)}
    set[C2P] q = {C2P(2), C2P(3)}
    print(len(p | q), len(p & q), C2P(1) in p - q, len(p ^ q))
    print(a | b >= a, a & b <= b, {1, 2} - {2} == {1})
    dict[str, set[int64]] d = {"k": {1}}
    d["k"] |= {2}
    print(sorted(d["k"]))
    # Many members through every operator, then a collection.
    set[int64] big = set[int64]()
    for i in range(2000):
        big.add(i)
    set[int64] evens = set[int64]()
    for i in range(0, 2000, 2):
        evens.add(i)
    gc.collect()
    print(len(big - evens), len(big & evens), len(big ^ evens), len(big | evens))
    big -= evens
    print(len(big), 3 in big, 4 in big)

# === case: sorted_any_iterable_2485 ===
# sorted() and sum() accept any iterable: a set, an oset, a dict (its keys), a
# variadic tuple, a range, a str, a generator, a user iterator.

def c3_neg(int64 v) -> int64:
    return -v

def c3_gen():
    yield 3
    yield 1
    yield 2

struct C3Countdown:
    int64 n

    def __iter__(self) -> C3Countdown:
        return self

    def __next__(self) -> int64:
        if self.n == 0:
            raise StopIteration()
        self.n -= 1
        return self.n

def c3_main():
    set[int64] s = {2, 1, 3}
    print(sorted(s), sorted(s, reverse=True), sorted(s, key=c3_neg))
    set[str] w = {"pear", "apple", "fig"}
    print(sorted(w))
    dict[str, int64] d = {"b": 1, "a": 2, "c": 0}
    print(sorted(d))
    oset[int64] o = oset[int64]()
    o.add(5)
    o.add(4)
    print(sorted(o))
    tuple[int64] tv = tuple([9, 7, 8])
    print(sorted(tv))
    print(sorted(range(4), reverse=True), sorted("cab"), sorted(c3_gen()))
    print(sorted(C3Countdown(3)), sorted((3, 1, 2)))
    set[str] e = set[str]()
    list[str] le = sorted(e)
    print(le, len(le))
    print(sum({1, 2, 3}), sum({1.5, 2.5}), sum(range(5)), sum(tv), sum({10, 20}, 5))
    dict[int64, str] ks = {1: "a", 2: "b"}
    print(sum(ks))
    print(sorted(s) == sorted(list(s)))

def main():
    print("== case: generic_iface_value_2484 ==")
    c0_main()
    print("== case: set_display_optional_2486 ==")
    c1_main()
    print("== case: set_operators_2487 ==")
    c2_main()
    print("== case: sorted_any_iterable_2485 ==")
    c3_main()
