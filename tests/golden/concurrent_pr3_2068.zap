# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): the runtime-visible
# fixes of the third concurrent-epic PR (#2068), one compile+link+run cycle.
# Banner `== case: <stem> ==` localizes a diff.
import concurrent as c
import statistics as st

# === case: alias_seam_2466 ===
# A stdlib import alias reaches the module-qualified seam constructor, the
# seam annotation type (in a binding and a parameter) and a qualified
# exception type in an `except` clause (#2466).

def c0_fill(c.Queue[int64] q):
    q.push(7)

def c0_main():
    c.Queue[int64] q = c.Queue()
    c0_fill(q)
    auto v, ok = q.pop()
    print(v.unwrap(), ok)
    try:
        print(st.mean([]))
    except st.StatisticsError as e:
        print("caught", e)
    auto ex = c.ThreadPoolExecutor()
    c.Future[int64] f = ex.submit(lambda: 6 * 7)
    print(f.result())
    ex.shutdown()

# === case: deque_fn_elements_2461 ===
# A collection whose element type is a function type is constructible, with
# the element type explicit or taken from the annotation (#2461).

def c1_show(int64 x):
    print("show", x)

def c1_twice(int64 x):
    print("twice", x * 2)

def c1_main():
    deque[fn(int64)] d = deque()
    d.append(c1_show)
    d.appendleft(c1_twice)
    for f in d:
        f(3)
    deque[fn() -> int64] g = deque[fn() -> int64]()
    g.append(lambda: 11)
    print(g.popleft()())
    dict[str, fn(int64)] table = dict[str, fn(int64)]()
    table["s"] = c1_show
    table["s"](5)
    print(len(d), len(g), len(table))

# === case: exception_keys_2462 ===
# Exception values are dict keys / set members hashed and compared by
# identity, as in Python (#2462).

def c2_main():
    Exception e = ValueError("v")
    Exception f = ValueError("v")
    dict[Exception, int64] d = {}
    d[e] = 1
    d[f] = 2
    d[e] = 3
    print(len(d), d[e], d[f], e in d)
    set[Exception] s = set[Exception]()
    s.add(e)
    s.add(e)
    print(len(s), e in s, f in s)
    ValueError v = ValueError("sub")
    s.add(v)
    print(len(s), v in s)
    list[Exception] xs = [e]
    print(e in xs, f in xs)
    print(e in "v and more")
    gc.collect()
    print(e in s, d[e])

# === case: exception_repr_2463 ===
# `repr` of an exception value names its dynamic class, built-in or a user
# `@exception` class, also as a list element (#2463).

@exception
struct C3AppError:
    str message

@exception(C3AppError)
struct C3DbError:
    str message

def c3_main():
    Exception e = ValueError("bad")
    print(repr(e))
    print(e)
    list[Exception] xs = [e, KeyError("k")]
    print(xs)
    C3AppError a = C3DbError("db down")
    print(repr(a))
    Exception u = C3AppError("app")
    print(repr(u))

# === case: generic_ctor_annotation_2467 ===
# A bare generic constructor takes its type arguments from the annotation it
# flows into (#2467): `Box[float64] c = Box(1)` is a `Box[float64]`.

struct C4Box[T]:
    T v

    def get(self) -> T:
        return self.v

def c4_main():
    C4Box[float64] f = C4Box(1)
    print(f.v, f.get() / 2.0)
    C4Box[int32] i = C4Box(v=40)
    print(i.get() + int32(2))

# === case: generic_generator_2460 ===
# A generic generator function (and a generic generator method) is iterable
# and feeds `next()`, `list()`, `sum()` and comprehensions (#2460).

def c5_results[T](list[T] xs):
    for x in xs:
        yield x

struct C5Walker:
    int64 n

    def each[T](self, list[T] xs):
        for x in xs:
            yield x

def c5_main():
    for v in c5_results([1, 2]):
        print(v)
    auto it = c5_results(["a", "b"])
    print(next(it))
    print(next(it))
    print(list(c5_results([1.5])))
    print(sum(c5_results([1, 2, 3])))
    print([x * 10 for x in c5_results([3, 4])])
    for s in C5Walker(1).each(["p", "q"]):
        print(s)

def main():
    print("== case: alias_seam_2466 ==")
    c0_main()
    print("== case: deque_fn_elements_2461 ==")
    c1_main()
    print("== case: exception_keys_2462 ==")
    c2_main()
    print("== case: exception_repr_2463 ==")
    c3_main()
    print("== case: generic_ctor_annotation_2467 ==")
    c4_main()
    print("== case: generic_generator_2460 ==")
    c5_main()
