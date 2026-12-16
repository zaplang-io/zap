# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): the runtime-visible
# fixes of the fourth concurrent-epic PR (#2068), one compile+link+run cycle.
# Banner `== case: <stem> ==` localizes a diff. Set iteration order is
# unspecified (#1066), so every set is printed through `sorted(list(...))`.
import gc

# === case: dict_tombstones_2480 ===
# Rounds of insert/delete of distinct keys reuse tombstones and rehash in
# place; before, every empty slot became a tombstone and the next probe for a
# missing key never terminated (found while adding set deletion, #2480).

def c7_main():
    dict[int64, int64] d = {}
    for i in range(200000):
        d[i] = i
        del d[i]
    print(len(d), 5 in d)
    dict[str, int64] m = {"keep": 1}
    for i in range(50000):
        m[str(i)] = i
        del m[str(i)]
    print(len(m), m["keep"])

# === case: generic_instance_2476 ===
# A generic struct / enum instance carries its type arguments: field reads,
# method results and method arguments are typed through them, and a field
# store into an instance is checked against the substituted field type.

struct C0Box[T]:
    T v

    def get(self) -> T:
        return self.v

    def put(self, T x):
        self.v = x

    def items(self) -> list[T]:
        return [self.v, self.v]

struct C0Pair[K, V]:
    K key
    V val

    def swap(self) -> C0Pair[V, K]:
        return C0Pair[V, K](key=self.val, val=self.key)

enum C0Res[T]:
    Ok(T value)
    Err(str msg)

    def get_or(self, T d) -> T:
        match self:
            case C0Res.Ok(v):
                return v
            case C0Res.Err(_):
                return d

def c0_main():
    C0Box[int64] b = C0Box[int64](v=1)
    auto u = b.get()
    int64 twice = u + b.v
    print(twice)
    b.put(5)
    b.v = b.v + 1
    print(b.get(), b.items())
    C0Box[float64] f = C0Box[float64](v=2)
    f.put(3)
    print(f.get() + 0.5)
    C0Pair[str, int64] p = C0Pair[str, int64](key="k", val=7)
    C0Pair[int64, str] q = p.swap()
    print(q.key + 1, q.val)
    C0Box[C0Box[str]] nested = C0Box[C0Box[str]](v=C0Box[str](v="inner"))
    print(nested.get().get())
    C0Res[int64] ok = C0Res[int64].Ok(4)
    C0Res[int64] bad = C0Res[int64].Err("no")
    print(ok.get_or(0) + bad.get_or(10))

# === case: iface_args_2479 ===
# Interface method calls through every receiver form (a parameter, a bounded
# type parameter, a parametrized interface value, a field, a call result)
# run with their arguments type-checked against the interface signature.

interface C1Sh:
    def sh(self, int64 n, *, str tag = "t") -> str

interface C1Sink[E]:
    def put(self, E v) -> int64

struct C1S:
    int64 k

    def sh(self, int64 n, *, str tag = "t") -> str:
        return f"{tag}{n + self.k}"

struct C1IntSink:
    int64 base

    def put(self, int64 v) -> int64:
        return self.base + v

struct C1Holder:
    C1Sh inner

    def go(self) -> str:
        return self.inner.sh(1, tag="field-")

interface C1Kw:
    def kw(self, int64 n, str a = "da", str b = "db") -> str

struct C1K:
    int64 z

    def kw(self, int64 n, str a = "da", str b = "db") -> str:
        return f"{n}:{a}:{b}"

def c1_kw(C1Kw k):
    print(k.kw(1, b="B", a="A"))
    print(k.kw(2))
    print(k.kw(4, b="y"))

def c1_via(C1Sh s) -> str:
    return s.sh(2)

def c1_gen[X: C1Sh](X s) -> str:
    return s.sh(3, tag="bound-")

def c1_feed[X: C1Sink[int64]](X s) -> int64:
    return s.put(40)

def c1_mk() -> C1Sh:
    return C1S(100)

def c1_main():
    print(c1_via(C1S(10)))
    print(c1_gen(C1S(20)))
    print(c1_feed(C1IntSink(2)))
    print(C1Holder(C1S(30)).go())
    print(c1_mk().sh(4, tag="call-"))
    c1_kw(C1K(0))

# === case: set_algebra_2480 ===
# The named set algebra: new-set forms take any number of iterable operands;
# in-place forms mutate the receiver; self-aliased forms are well-defined.

@derive(Hash, Eq)
struct C2P:
    int64 x

def c2_xs(set[C2P] s) -> list[int64]:
    return sorted([p.x for p in s])

def c2_main():
    set[int64] a = {1, 2, 3, 4}
    set[int64] b = {3, 4, 5}
    print(
        sorted(list(a.union(b))),
        sorted(list(a.union())),
        sorted(list(a.union(b, [9], range(20, 22)))),
    )
    print(sorted(list(a.intersection(b))), sorted(list(a.intersection(b, [4, 7]))))
    print(sorted(list(a.difference(b))), sorted(list(a.difference(b, {1}))))
    print(
        sorted(list(a.symmetric_difference(b))),
        sorted(list(a.symmetric_difference([1, 1, 8]))),
    )
    print(a.issubset(b), a.issubset([0, 1, 2, 3, 4, 5]), {3, 4}.issubset(b))
    print(a.issuperset({1, 2}), a.issuperset(b), a.isdisjoint(b), a.isdisjoint([7, 8]))
    print(sorted(list(a)), sorted(list(b)))
    set[int64] c = a.copy()
    c.add(99)
    print(len(a), len(c), 99 in a, 99 in c)
    c.update(b, [100])
    print(sorted(list(c)))
    c.intersection_update([1, 2, 3, 100, 200])
    print(sorted(list(c)))
    c.difference_update({1}, [100])
    print(sorted(list(c)))
    c.symmetric_difference_update([3, 4])
    print(sorted(list(c)))
    set[int64] d = {5, 6}
    d.symmetric_difference_update(d)
    set[int64] e = {7, 8}
    e.difference_update(e)
    set[int64] g = {9}
    g.intersection_update(g)
    g.update(g)
    print(len(d), len(e), sorted(list(g)))
    set[str] w = {"a", "b"}
    print(sorted(list(w.union(["c"]))), sorted(list(w.intersection({"b", "z"}))))
    set[float64] fl = {1.5, 2.5}
    print(sorted(list(fl.difference([2.5]))), fl.issuperset([1.5]))
    set[C2P] ps = {C2P(1), C2P(2)}
    set[C2P] qs = {C2P(2), C2P(3)}
    print(
        c2_xs(ps.union(qs)),
        c2_xs(ps.intersection(qs)),
        c2_xs(ps.symmetric_difference(qs)),
    )
    ps.symmetric_difference_update(qs)
    print(c2_xs(ps), ps.isdisjoint(qs), ps.issubset([C2P(1), C2P(3), C2P(5)]))

# === case: set_gc_pressure_2480 ===
# A struct member whose `__eq__` / `__hash__` collect mid-probe: every
# intermediate set of the algebra stays rooted, and many add/discard rounds
# reuse tombstones without ever filling the table.

struct C3K:
    str name

    def __hash__(self) -> int64:
        gc.collect()
        return len(self.name)

    def __eq__(self, C3K other) -> bool:
        gc.collect()
        return self.name == other.name

def c3_names(set[C3K] s) -> list[str]:
    return sorted([k.name for k in s])

def c3_main():
    set[C3K] a = {C3K("alpha"), C3K("beta"), C3K("gamma")}
    set[C3K] b = {C3K("beta"), C3K("delta")}
    print(c3_names(a.union(b)))
    print(c3_names(a.intersection(b)), c3_names(a.difference(b)))
    print(c3_names(a.symmetric_difference(b)))
    a.symmetric_difference_update(b)
    print(c3_names(a))
    a.remove(C3K("delta"))
    a.discard(C3K("nope"))
    print(c3_names(a), a.issuperset([C3K("alpha")]))
    set[int64] churn = set[int64]()
    for i in range(200000):
        churn.add(i)
        churn.discard(i - 3)
    print(len(churn), sorted(list(churn)))
    for i in range(100000):
        churn.add(i % 7)
        churn.remove(i % 7)
    print(len(churn))

# === case: set_mutation_2480 ===
# remove / discard / pop / clear, with Python's KeyError on a missing member
# and on an empty pop, for every member kind.

def c4_main():
    set[int64] s = {1, 2, 3}
    s.discard(1)
    s.discard(42)
    s.remove(2)
    print(sorted(list(s)))
    try:
        s.remove(7)
    except KeyError as e:
        print("KeyError", e)
    print(s.pop(), len(s))
    try:
        print(s.pop())
    except KeyError as e:
        print("KeyError", e)
    set[int64] many = {10, 20, 30, 40}
    list[int64] popped = []
    while len(many) > 0:
        popped.append(many.pop())
    print(sorted(list(popped)), len(many))
    many.add(5)
    many.clear()
    print(len(many), 5 in many)
    many.add(6)
    print(sorted(list(many)))
    set[str] t = {"x", "y"}
    t.remove("x")
    try:
        t.remove("q")
    except KeyError as e:
        print("KeyError", e)
    print(t.pop(), len(t))
    set[float64] f = {0.5, 1.5}
    f.remove(0.5)
    f.discard(-0.0)
    print(sorted(list(f)))
    try:
        f.remove(9.25)
    except KeyError as e:
        print("KeyError", e)
    set[bool] bs = {True}
    bool bv = bs.pop()
    print(bv, len(bs))
    set[C2P] ps = {C2P(1)}
    ps.remove(C2P(1))
    print(len(ps))
    set[ValueError] es = set[ValueError]()
    ValueError ve = ValueError("boom")
    es.add(ve)
    es.discard(ValueError("boom"))
    print(len(es))
    es.remove(ve)
    print(len(es))

# === case: sync_user_names_2478 ===
# A user type named like an internal sync handle type is an ordinary type,
# and every sync primitive keeps working beside it.

struct SyncMutex:
    int64 z

struct SyncCondition:
    str tag

def c5_main():
    auto m = sync.Mutex()
    with m:
        print("locked", SyncMutex(3).z)
    auto lk = threading.Lock()
    print(lk.acquire(), lk.locked())
    lk.release()
    auto c = sync.Condition()
    print(SyncCondition("t").tag, c != None)
    auto ev = sync.Event()
    ev.set()
    print(ev.is_set())

# === case: tuple_type_args_2477 ===
# `tuple[A, B, ...]` is the fixed tuple; `tuple[T]` / `tuple[T, ...]` the
# variadic one.

def c6_second((str, int64) t) -> int64:
    return t[1]

def c6_count(tuple[int64] t) -> int64:
    return len(t)

def c6_main():
    print(c6_second(("a", 2)))
    (str, int64, bool) u = ("b", 3, True)
    print(u[1] + 1, u[0], u[2])
    tuple[int64] v = tuple([1, 2, 3])
    print(c6_count(v))
    dict[str, (int64, int64)] spans = {"x": (1, 4)}
    print(spans["x"][1] - spans["x"][0])

def main():
    print("== case: dict_tombstones_2480 ==")
    c7_main()
    print("== case: generic_instance_2476 ==")
    c0_main()
    print("== case: iface_args_2479 ==")
    c1_main()
    print("== case: set_algebra_2480 ==")
    c2_main()
    print("== case: set_gc_pressure_2480 ==")
    c3_main()
    print("== case: set_mutation_2480 ==")
    c4_main()
    print("== case: sync_user_names_2478 ==")
    c5_main()
    print("== case: tuple_type_args_2477 ==")
    c6_main()
