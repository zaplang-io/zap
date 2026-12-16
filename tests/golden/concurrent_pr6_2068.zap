# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): the runtime-visible
# fixes of the sixth concurrent-epic PR (#2068), one compile+link+run cycle.
# Banner `== case: <stem> ==` localizes a diff. Set and dict iteration order
# is unspecified (#1066), so every set / dict is printed through `sorted(...)`.
import collections
import gc

# === case: collection_invariance_2493 ===
# A fresh build (display, comprehension, `*spread`) converts each element
# into an Optional / float / interface element; the values read back right.

interface C0Shape:
    def area(self) -> float64

struct C0Sq:
    float64 s

    def area(self) -> float64:
        return self.s * self.s

def c0_total(list[Optional[int64]] xs) -> int64:
    int64 t = 0
    for x in xs:
        if x is not None:
            t += x
    return t

def c0_main():
    list[int64] a = [1, 2, 3]
    list[Optional[int64]] b = [x for x in a]
    list[Optional[int64]] c = [*a, None]
    list[float64] f = [*a, 0.5]
    list[float64] g = [1, 2]
    list[C0Sq] q = [C0Sq(2.0), C0Sq(3.0)]
    list[C0Shape] sh = [*q]
    list[C0Shape] sh2 = [s for s in q]
    set[int64] s = {4, 5}
    set[Optional[int64]] so = {None, *s}
    print(c0_total(b), c0_total(c), len(c), c[3] is None)
    print(f, g, sum(f))
    print(sh[0].area(), sh[1].area(), sh2[1].area())
    print(len(so), None in so, 4 in so, 6 in so)
    gc.collect()
    print(c0_total([x for x in a]), c0_total([*a, *a]))

# === case: sort_key_2490_2491 ===
# key= takes a lambda, a builtin (len / abs / str / int / ord), str.method, a
# def, or None, on sorted / list.sort / min / max; ties keep their order.

struct C1P:
    int64 x
    str name

def c1_neg(int64 v) -> int64:
    return -v

def c1_main():
    list[int64] l = [3, 1, 2]
    print(sorted(l, key=lambda v: -v), sorted(l, key=None), sorted(l, key=c1_neg))
    dict[str, int64] d = {"bb": 1, "a": 2, "ccc": 3}
    print(sorted(d, key=len), max(d, key=len), min(d, key=len))
    list[str] w = ["b", "A", "c"]
    w.sort(key=str.lower)
    print(w)
    w.sort(key=str.lower, reverse=True)
    print(w)
    list[int64] m = [3, -7, 2, -1]
    print(sorted(m, key=abs), min(m, key=abs), max(m, key=abs))
    print(sorted([10, 9, 100], key=str), sorted(["10", "9", "100"], key=int))
    print(sorted("bac", key=ord))
    list[C1P] ps = [C1P(2, "b"), C1P(1, "a"), C1P(2, "a")]
    ps.sort(key=lambda p: p.name + str(p.x))
    print([p.name + str(p.x) for p in ps])
    print(min(ps, key=lambda p: p.x).name, max(ps, key=lambda p: p.name).name)
    int64 pivot = 5
    print(sorted([1, 9, 4, 6], key=lambda v: abs(v - pivot)))
    print(sorted(["aa", "b", "cc", "d"], key=len))
    set[int64] s = {5, 1, 3}
    print(min(s, key=lambda v: -v), sorted(s, key=lambda v: v % 3))

# === case: builtins_any_iterable_2492 ===
# min / max / any / all / enumerate / zip / map / filter / str.join take any
# iterable; any / all test truthiness; filter(None, xs) keeps the truthy.

struct C2Count:
    int64 n

    def __iter__(self) -> C2Count:
        return self

    def __next__(self) -> (int64, bool):
        if self.n == 0:
            return (0, False)
        self.n -= 1
        return (self.n, True)

def c2_gen(int64 n):
    for i in range(n):
        yield i * 2

def c2_main():
    set[int64] s = {3, 1, 2}
    set[str] t = {"b", "a"}
    print(min(s), max(s), max(range(5)), min((4, 7, 2)), max("zab"), min(c2_gen(4)))
    print(max(C2Count(4)), min({"k": 1, "a": 2}), min(set[int64](), default=-1))
    print(any(s), all(s), any({0}), all({0, 1}), any(range(0)), all(range(0)))
    print(any([0, 0]), any(["", "x"]), all(["a", ""]), all([[1], [2]]), any([0.0, 0.5]))
    print(
        sorted(list(enumerate(s))) == sorted(list(enumerate(s))),
        len(list(enumerate(s))),
    )
    print(list(enumerate("ab")), list(enumerate("ab", 10)), list(enumerate(range(3))))
    print(
        list(zip([1, 2, 3], "xy")),
        list(zip(range(3), [True, False, True], (7, 8, 9))),
    )
    print(list(zip([1], [])), list(enumerate([])))
    print(sorted(list(map(str, s))), sorted(list(filter(None, {0, 4, 5}))))
    print(
        list(map(lambda v: v * v, range(4))),
        list(filter(lambda v: v % 2 == 1, range(6))),
    )
    print(
        list(map(lambda a, b: a + b, [1, 2, 3], (10, 20))),
        list(map(len, ["ab", "c"])),
    )
    print(list(filter(None, ["", "a", "", "b"])), list(filter(None, [0, 1, 2, 0])))
    print(",".join(sorted(t)), "-".join(("x", "y")), "+".join(["k"]), ".".join("abc"))
    print(len(",".join(t)), "|".join(map(str, range(3))), "".join((c for c in "xyz")))
    for i, x in enumerate((5, 6)):
        print(i, x)
    for a, b in zip("pq", range(5)):
        print(a, b)
    list[(int64, int64)] e = list(enumerate([7, 8]))
    print(e[1], e[1][0] + e[1][1])

# === case: dict_merge_2494 ===
# a | b is a new dict (right side wins); a |= b updates in place from a dict
# or an iterable of (key, value) pairs; aliases see the in-place update.

def c3_show(dict[str, int64] d) -> str:
    list[str] parts = []
    for k in sorted(d):
        parts.append(k + "=" + str(d[k]))
    return ",".join(parts)

def c3_main():
    dict[str, int64] a = {"a": 1, "b": 2}
    dict[str, int64] b = {"b": 20, "c": 30}
    dict[str, int64] m = a | b
    print(c3_show(m), c3_show(a), c3_show(b))
    print(c3_show(b | a), c3_show(a | {}), c3_show({} | a))
    dict[str, int64] alias = a
    a |= b
    print(c3_show(a), c3_show(alias))
    a |= [("d", 4), ("a", 100)]
    a |= (("e", 5),)
    print(c3_show(a))
    list[(str, int64)] ps = [("f", 6)]
    a |= ps
    a |= {}
    print(c3_show(a), len(a))
    dict[int64, list[int64]] g = {1: [1]}
    dict[int64, list[int64]] h = g | {2: [2, 2]}
    print(len(h), h[2], len(g))
    gc.collect()
    print(c3_show(m | a))

# === case: generic_iface_sema_2495 ===
# A generic struct instance conforms to a generic interface instantiation; a
# generic supertype's arguments flow down; E is inferred from Sink[E].

interface C4Source[E]:
    def get(self) -> E

interface C4Bag[E]: C4Source[E]
    def size(self) -> int64

interface C4Sink[E]:
    def put(self, E v) -> int64

struct C4Box[T]:
    T item

    def get(self) -> T:
        return self.item

struct C4IB:
    int64 v

    def get(self) -> int64:
        return self.v

    def size(self) -> int64:
        return 1

struct C4IntSink:
    int64 base

    def put(self, int64 v) -> int64:
        return self.base + v

struct C4ListSink[T]:
    list[T] items

    def put(self, T v) -> int64:
        self.items.append(v)
        return len(self.items)

def c4_feed[E](C4Sink[E] s, E v) -> int64:
    return s.put(v)

def c4_pull[E](C4Source[E] s) -> E:
    return s.get()

def c4_main():
    C4Source[str] a = C4Box[str]("x")
    C4Bag[int64] b = C4IB(4)
    C4Sink[int64] s = C4IntSink(100)
    print(a.get(), b.get(), b.size(), c4_feed(s, 9))
    C4Source[int64] bi = C4Box[int64](42)
    C4Sink[str] ls = C4ListSink[str]([])
    print(c4_pull(a), c4_pull(bi) + 1, c4_feed(ls, "p"), c4_feed(ls, "q"))
    C4Source[int64] fromb = C4IB(7)
    print(c4_pull(fromb))

# === case: dict_optional_key_2496 ===
# dict[Optional[K], V] displays take None and bare keys; bare keys probe it;
# a Counter keyed by Optional[K] takes bare keys too.

def c5_main():
    dict[Optional[int64], int64] a = {None: 1, 2: 3}
    print(len(a), a[None], a[2], 2 in a, None in a, 5 in a)
    dict[Optional[int64], int64] d = {}
    d[None] = 1
    d[2] = 3
    d[2] = 4
    print(2 in d, d[2], d.get(2), d.get(9, 0), d.get(None), len(d))
    del d[2]
    print(2 in d, len(d), None in d)
    dict[Optional[str], list[int64]] e = {"k": [1], None: []}
    e["k"].append(2)
    print(e["k"], len(e[None]), "k" in e, "z" not in e)
    collections.Counter[Optional[int64]] c = collections.Counter[Optional[int64]]()
    c[2] += 1
    c[2] += 1
    print(c[2], 2 in c, c[3])

def main():
    print("== case: collection_invariance_2493 ==")
    c0_main()
    print("== case: sort_key_2490_2491 ==")
    c1_main()
    print("== case: builtins_any_iterable_2492 ==")
    c2_main()
    print("== case: dict_merge_2494 ==")
    c3_main()
    print("== case: generic_iface_sema_2495 ==")
    c4_main()
    print("== case: dict_optional_key_2496 ==")
    c5_main()
