# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): the runtime-visible
# fixes of the seventh concurrent-epic PR (#2068), one compile+link+run cycle.
# Banner `== case: <stem> ==` localizes a diff. Set and dict iteration order
# is unspecified (#1066), so every set / dict is printed through `sorted(...)`.
import collections
import gc

# === case: dict_methods_2505 ===
# Python's dict mutation methods. Dict order is unspecified (#1066), so the
# entry `popitem()` returns is checked by membership, not by value.

@derive(Hash, Eq)
struct C4P:
    int64 x

def c4_main():
    dict[str, int64] d = {"a": 1}
    d.update({"b": 2})
    d.update([("c", 3)])
    d.update(x=7, y=8)
    d.update()
    d.update([])
    d.update({})
    print(d.pop("a"), d.pop("zz", 0), d.setdefault("e", 5), d.setdefault("e", 9))
    print(sorted(d.items()))
    auto alias = d
    (str, int64) p = d.popitem()
    print(len(d), p[0] not in d, p[0] in ["b", "c", "e", "x", "y"])
    d.clear()
    print(len(d), d, len(alias))
    d["q"] = 1
    print(d)
    try:
        d.pop("missing")
    except KeyError as e:
        print("KeyError", e)
    d.clear()
    try:
        d.popitem()
    except KeyError as e:
        print("KeyError", e)
    dict[Optional[int64], str] o = {}
    print(
        o.setdefault(None, "n"),
        o.setdefault(2, "two"),
        o.pop(2),
        o.pop(None),
        len(o),
    )
    dict[str, Optional[int64]] so = {}
    print(so.setdefault("k"), len(so), so.setdefault("k", 3))
    dict[int64, float64] f = {1: 1.5}
    print(f.popitem(), f.pop(3, 2.5), len(f))
    dict[float64, bool] fb = {0.5: True}
    print(fb.popitem())
    dict[C4P, str] sp = {C4P(1): "one"}
    print(sp.setdefault(C4P(2), "two"), sp.pop(C4P(1)), len(sp), sp.popitem()[1])
    dict[(int64, str), int64] tk = {}
    tk.update([((1, "a"), 1), ((2, "b"), 2)])
    print(tk.pop((1, "a")), tk.setdefault((3, "c"), 3), sorted(tk.items()))
    dict[str, list[int64]] groups = {}
    for w in ["apple", "avocado", "banana", "blueberry", "cherry"]:
        groups.setdefault(w[0:1], []).append(len(w))
    print([(k, groups[k]) for k in sorted(groups.keys())])
    # Draining with popitem() is linear and visits every entry once.
    dict[int64, int64] big = {}
    for i in range(2000):
        big[i] = i
    int64 total = 0
    while len(big) > 0:
        (int64, int64) kv = big.popitem()
        total += kv[1]
    gc.collect()
    print(total, len(big))
    # Re-filling after clear() / popitem() reuses the dict.
    for i in range(5):
        big[i] = i * i
    big.update({5: 25})
    print(sorted(big.items()))

# === case: dunder_none_index_2507 ===
# A bare `None` index / value / member against a dunder's `Optional[K]`
# parameter, and `Counter` / `defaultdict` of `Optional` keys.

struct C6M:
    dict[Optional[int64], int64] d

    def __getitem__(self, Optional[int64] k) -> int64:
        return self.d.get(k, -1)

    def __setitem__(self, Optional[int64] k, Optional[int64] v):
        self.d[k] = v.unwrap_or(0) if v is not None else 99

    def __delitem__(self, Optional[int64] k):
        del self.d[k]

    def __contains__(self, Optional[int64] k) -> bool:
        return k in self.d

def c6_zero() -> int64:
    return 0

def c6_main():
    C6M m = C6M(d={})
    print(m[None], m[2])
    m[None] = 5
    m[2] = None
    m[3] = 4
    print(m[None], m[2], m[3], None in m, 2 in m, 7 in m, None not in m)
    m[None] += 10
    print(m[None])
    del m[None]
    print(None in m, len(m.d))
    collections.Counter[Optional[int64]] c = collections.Counter[Optional[int64]]()
    c[None] += 1
    c[None] += 1
    c[2] += 1
    print(c[None], c[2], c[5], None in c)
    collections.defaultdict[Optional[str], int64] dd = collections.defaultdict(c6_zero)
    dd[None] += 3
    dd["a"] += 1
    print(dd[None], dd["a"], len(dd))

# === case: oset_hashable_elements_2506 ===
# `oset` of struct, tuple, `Optional` and float elements: first-add order,
# dedup by value, membership, `get`, equality and iteration.

@derive(Hash, Eq)
struct C5P:
    int64 x
    str s

def c5_kt(int64 v) -> (int64, str):
    return (v % 2, str(v))

def c5_main():
    oset[C5P] o = oset[C5P]()
    o.add(C5P(1, "a"))
    o.add(C5P(2, "b"))
    o.add(C5P(1, "a"))
    print(len(o), C5P(1, "a") in o, C5P(3, "c") in o, o.get(1).s, [p.x for p in o])
    oset[Optional[int64]] q = oset[Optional[int64]]()
    q.add(None)
    q.add(1)
    q.add(None)
    q.add(2)
    print(len(q), 1 in q, None in q, 3 in q, q.contains(2), q.contains(None), list(q))
    oset[(int64, str)] t = oset[int64, str]()
    for v in [3, 1, 3, 2, 1]:
        t.add(c5_kt(v))
    gc.collect()
    print(list(t), (1, "3") in t, t.get(0), len(t))
    oset[(int64, str)] t2 = oset[int64, str]([(1, "3"), (1, "1"), (0, "2")])
    print(t == t2, t2 == oset[int64, str]([(1, "3"), (1, "1")]))
    oset[float64] f = oset[float64]([1.5, -0.0, 0.0, 2.5, 1.5])
    print(list(f), 2.5 in f, 0.0 in f, f.get(0), len(f))
    try:
        f.add(float("nan"))
    except ValueError:
        print("ValueError")
    for x in t:
        print(x[0], x[1])

# === case: tuple_call_result_store_2508 ===
# A tuple (or flat value struct) returned by value lives in the caller's
# reused stack spill; every store that outlives the expression keeps a heap
# copy, so a loop storing call results reads back each iteration's value.
# `gc.collect()` between the stores and the reads moves / frees what it can.

struct C0Hold:
    (int64, int64) t

value struct C0V:
    int64 a
    int64 b

def c0_kt(int64 v) -> (int64, int64):
    return (v % 2, v)

def c0_ks(int64 v) -> (int64, str):
    return (v % 2, str(v))

def c0_kv(int64 v) -> C0V:
    return C0V(a=v, b=v * 10)

list[(int64, int64)] c0_kept = []

def c0_stash(int64 v):
    c0_kept.append(c0_kt(v))  # noqa

def c0_gen(list[int64] xs):
    for v in xs:
        auto t = c0_kt(v)
        yield 0
        gc.collect()
        yield t[1]

def c0_gen_v(list[int64] xs):
    for v in xs:
        auto t = c0_kv(v)
        yield 0
        yield t.b

def c0_yield_pairs(list[int64] xs):
    for v in xs:
        yield c0_kt(v)

def c0_worker(channel[C0V] ch, int64 v):
    ch <- c0_kv(v)

def c0_main():
    list[int64] xs = [3, 1, 2]
    list[(int64, int64)] r = []
    list[(int64, str)] rs = []
    list[(int64, int64)] ins = []
    list[(int64, int64)] at = [(0, 0), (0, 0), (0, 0)]
    dict[int64, (int64, int64)] d = {}
    dict[(int64, int64), int64] dk = {}
    set[(int64, int64)] st = set[int64, int64]()
    auto dq = deque[int64, int64]()
    auto h = heap[int64, int64]()
    list[C0Hold] hs = []
    list[Optional[(int64, int64)]] os = []
    list[((int64, int64), int64)] nested = []
    list[(C0V, int64)] vt = []
    list[C0V] vs = []
    int64 i = 0
    for v in xs:
        r.append(c0_kt(v))
        rs.append(c0_ks(v))
        ins.insert(0, c0_kt(v))
        at[i] = c0_kt(v)
        d[v] = c0_kt(v)
        dk[c0_kt(v)] = v
        st.add(c0_kt(v))
        dq.append(c0_kt(v))
        h.push(c0_kt(v))
        hs.append(C0Hold(t=c0_kt(v)))
        Optional[(int64, int64)] o = c0_kt(v)
        os.append(o)
        nested.append((c0_kt(v), v))
        vt.append((c0_kv(v), v))
        vs.append(c0_kv(v))
        i += 1
    gc.collect()
    print(r)
    print(rs)
    print(ins, at)
    print(sorted(d.items()), sorted(dk.items()), sorted(st))
    print(list(dq), h.pop(), h.pop(), h.pop())
    print([x.t for x in hs], os)
    print(nested)
    print([(p[0].a, p[0].b, p[1]) for p in vt], [(x.a, x.b) for x in vs])
    # A struct field assigned from a call result in place.
    list[C0Hold] hs2 = [C0Hold(t=(0, 0)), C0Hold(t=(0, 0)), C0Hold(t=(0, 0))]
    i = 0
    for v in xs:
        hs2[i].t = c0_kt(v)
        i += 1
    gc.collect()
    print([x.t for x in hs2])
    # Builtins: map / sorted / min / max keys / comprehensions / merge.
    print(list(map(c0_kt, xs)))
    print(sorted(xs, key=c0_kt), sorted(xs, key=lambda v: (v % 2, v)))
    print(max(xs, key=c0_kt), min(xs, key=c0_kt))
    print(
        max(xs, key=lambda v: (v % 2, -v)),
        min([5, 4, 7, 6], key=lambda v: (v % 2, -v)),
    )
    print([c0_kt(v) for v in xs])
    print(sorted({v: c0_kt(v) for v in xs}.items()))
    print(list(heap.merge([3, 5], [1, 4], key=c0_kt)))
    # Variable-to-variable: the previous binding is not the next call's slot.
    (int64, int64) prev = (9, 9)
    (int64, int64) cur = (8, 8)
    for v in xs:
        prev = cur
        cur = c0_kt(v)
    print(prev, cur)
    # Closures capture by value, as an int64 local does.
    list[fn() -> (int64, int64)] fs = []
    list[fn() -> int64] fi = []
    for v in xs:
        auto t = c0_kt(v)
        auto n = v
        fs.append(lambda: t)
        fi.append(lambda: n)
    gc.collect()
    print([f() for f in fs], [f() for f in fi])
    # Generators persist a tuple / value-struct local across `yield`.
    print(list(c0_gen(xs)), list(c0_gen_v(xs)), list(c0_yield_pairs(xs)))
    # A call result kept past its frame (a callee appends to a global list).
    for v in xs:
        c0_stash(v)
    gc.collect()
    print(c0_kept)  # noqa
    # A value struct sent on a channel from spawned coroutines.
    auto ch = channel[C0V](3)
    for v in xs:
        spawn c0_worker(ch, v)
    list[int64] got = []
    for j in range(3):
        C0V g = <-ch
        got.append(g.b)
    print(sorted(got))

# === case: tuple_channel_2514 ===
# `channel[(A, B)]`: buffered and unbuffered, call-result sends from spawned
# coroutines, `select` receive, str fields; each send carries a heap copy.

def c2_kt(int64 v) -> (int64, str):
    return (v, "n" + str(v))

def c2_send(channel[(int64, str)] ch, int64 v):
    ch <- c2_kt(v)

def c2_main():
    auto buf = channel[int64, str](4)
    for v in [3, 1, 2]:
        buf <- c2_kt(v)
    buf <- (4, "lit")
    close(buf)
    list[(int64, str)] got = []
    for j in range(4):
        got.append(<-buf)
    gc.collect()
    print(got)
    auto ch = channel[int64, str]()
    for v in [5, 6, 7]:
        spawn c2_send(ch, v)
    list[(int64, str)] recv = []
    for j in range(3):
        select:
            case p = <-ch:
                recv.append(p)
    print(sorted(recv))
    auto pairs = channel[(int64, int64), str](1)
    pairs <- ((1, 2), "x")
    ((int64, int64), str) q = <-pairs
    print(q, q[0][1])

# === case: tuple_global_2513 ===
# A module-level global of tuple type: initialized, read, reassigned from a
# call result inside a function, and a `const` tuple.

(int64, int64) c3_g = (7, 7)
const (int64, str) C3_C = (1, "a")
Optional[(int64, int64)] c3_og = None

def c3_kt(int64 v) -> (int64, int64):
    return (v % 2, v)

def c3_set(int64 v):
    c3_g = c3_kt(v)  # noqa
    c3_og = c3_kt(v + 1)  # noqa

def c3_main():
    print(c3_g, C3_C, c3_og)  # noqa
    c3_set(3)
    auto before = c3_g  # noqa
    c3_set(4)
    gc.collect()
    print(before, c3_g, c3_og)  # noqa

def main():
    print("== case: dict_methods_2505 ==")
    c4_main()
    print("== case: dunder_none_index_2507 ==")
    c6_main()
    print("== case: oset_hashable_elements_2506 ==")
    c5_main()
    print("== case: tuple_call_result_store_2508 ==")
    c0_main()
    print("== case: tuple_channel_2514 ==")
    c2_main()
    print("== case: tuple_global_2513 ==")
    c3_main()
