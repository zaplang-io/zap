# Golden fixture (#2562): `None` is a value of every interface type (interfaces
# are nullable references, D-0014). Passing `None` to an interface parameter
# (positional, keyword or defaulted), returning it, storing it in a local, a
# field, a tuple, a list / dict element or a generic `T`, and widening a `None`
# reference struct to an interface all keep the `None` interface. A method call
# on it raises a catchable `NullReferenceError` (#1489/#1493), rendering it
# prints `None`, and `print(..., file=None)` writes to stdout. Interface values
# stored by an indexed store, a variadic `*args` list or a `**kwargs` dict own
# a heap copy of their pair, so they survive the storing frame (`clobber`
# reuses its stack before they are read).
interface Reading:
    def read(self) -> int64

struct Measure:
    int64 number

    def read(self) -> int64:
        return self.number

struct Holder:
    Reading item

struct Defaulted:
    Reading item = None

def ignore(Reading item) -> int64:
    return 42

def two(int64 n, Reading item) -> int64:
    if item is None:
        return n
    return n + item.read()

def defaulted(Reading item = None) -> bool:
    return item is None

def give(bool present) -> Reading:
    if present:
        return Measure(5)
    return None

def same[T](T x) -> T:
    return x

def first[T](list[T] xs) -> T:
    return xs[0]

def widen(Measure m) -> Reading:
    return m

def safe_read(Reading r) -> int64:
    try:
        return r.read()
    except NullReferenceError:
        return -1

def set_at(list[Reading] xs, int64 n):
    Reading item = Measure(n)
    xs[0] = item

def put(dict[str, Reading] d, int64 n):
    Reading item = Measure(n)
    d["k"] = item

def gather(Reading... rs) -> list[Reading]:
    return rs

def keep(int64 n) -> list[Reading]:
    return gather(Measure(n))

def collect(Reading **rs) -> dict[str, Reading]:
    return rs

def keep_kw(int64 n) -> dict[str, Reading]:
    return collect(a=Measure(n))

def clobber(int64 depth) -> int64:
    # Reuse the stack of the frames that built the values above.
    list[int64] xs = [depth, depth + 1, depth + 2]
    if depth == 0:
        return xs[0]
    return clobber(depth - 1) + xs[2]

def main():
    # The issue's reproduction, then keyword and mixed forms.
    print(ignore(None))
    print(ignore(item=None))
    print(two(1, None))
    print(two(item=None, n=2))
    print(two(3, Measure(4)))

    # A `None` default and an explicit `None` / value argument.
    print(defaulted())
    print(defaulted(None))
    print(defaulted(Measure(1)))

    # Returns and locals.
    Reading r = give(False)
    print(r is None)
    print(give(True).read())
    Reading s = Measure(6)
    s = None
    print(s is None)

    # Rendering a `None` interface.
    print(r)
    print(str(r))
    print(f"<{r}>")

    # A method call on a `None` interface raises NullReferenceError.
    try:
        print(r.read())
        print("WRONG: read on None did not raise")
    except NullReferenceError:
        print("caught read")
    try:
        print(s.read())
    except Exception:
        print("caught read as Exception")
    print(safe_read(None))
    print(safe_read(Measure(8)))

    # Fields.
    Holder h = Holder(item=None)
    print(h.item is None)
    print(h)
    h.item = Measure(9)
    print(h.item.read())
    h.item = None
    print(h.item is None)
    print(Defaulted().item is None)

    # Collection elements.
    list[Reading] xs = [None, Measure(10)]
    xs.append(None)
    xs.insert(0, None)
    print(len(xs))
    print(xs[0] is None)
    print(xs[2].read())
    print(xs[3] is None)
    print(xs)
    xs[2] = None
    print(xs[2] is None)
    dict[str, Reading] d = {"a": None}
    Reading eleven = Measure(11)
    d["b"] = eleven
    print(d["a"] is None)
    print(d["b"].read())

    # Generic `T` bound to the interface, and a tuple field.
    print(same(r) is None)
    print(first(xs) is None)
    auto t = (r, 1)
    print(t[0] is None)

    # A `None` reference struct widens to the `None` interface.
    Measure m = None
    Reading w = widen(m)
    print(w is None)
    print(widen(Measure(12)).read())

    # Stored pairs survive the storing frame.
    list[Reading] slots = [None]
    set_at(slots, 13)
    dict[str, Reading] bag = {}
    put(bag, 14)
    auto kept = keep(15)
    auto kept_kw = keep_kw(16)
    print(clobber(8))
    print(slots[0].read())
    print(bag["k"].read())
    print(kept[0].read())
    print(kept_kw["a"].read())

    # `Optional[Reading]` keeps its own None path.
    Optional[Reading] o = None
    print(o.is_none())

    # A `None` TextWriter means standard output, as in Python.
    TextWriter out = None
    print("to stdout", file=out)
    print("flushed", file=out, flush=True)
