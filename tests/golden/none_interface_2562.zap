# Golden fixture (#2562): `None` is a value of every interface type (interfaces
# are nullable references, D-0014). Passing `None` to an interface parameter
# (positional, keyword or defaulted), returning it, storing it in a local, a
# field, a tuple, a list / dict element or a generic `T`, and widening a `None`
# reference struct to an interface all keep the `None` interface. A method call
# on it raises a catchable `NullReferenceError` (#1489/#1493), rendering it
# prints `None`, and `print(..., file=None)` writes to stdout. Interface values
# stored by an indexed store, a variadic `*args` list or a `**kwargs` dict own
# a heap copy of their pair, so they survive the storing frame (`clobber`
# reuses its stack before they are read). A `None` interface crosses every
# by-value call boundary (D-0016 passes the pair by value): an argument, a
# return, an interface method, a function value, a closure capture and `spawn`. A concrete conformer stored by index
# (`xs[i] = Measure(..)`, `d[k] = Measure(..)`) widens to the interface like a
# literal or `append` does (#2573).
interface Reading:
    def read(self) -> int64
    def peer(self) -> Reading
    def same(self, Reading other) -> bool

struct Measure:
    int64 number

    def read(self) -> int64:
        return self.number

    def peer(self) -> Reading:
        return None

    def same(self, Reading other) -> bool:
        return other is None

value struct Fixed:
    int64 number

    def read(self) -> int64:
        return self.number

    def peer(self) -> Reading:
        return Measure(self.number)

    def same(self, Reading other) -> bool:
        return False

enum Color:
    Red
    Green

    def read(self) -> int64:
        return 7

    def peer(self) -> Reading:
        return None

    def same(self, Reading other) -> bool:
        return False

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

def set_direct(list[Reading] xs, int64 n):
    xs[0] = Measure(n)

def put_direct(dict[str, Reading] d, int64 n):
    d["k"] = Fixed(n)

def gather(Reading... rs) -> list[Reading]:
    return rs

def keep(int64 n) -> list[Reading]:
    return gather(Measure(n))

def collect(Reading **rs) -> dict[str, Reading]:
    return rs

def keep_kw(int64 n) -> dict[str, Reading]:
    return collect(a=Measure(n))

def is_none(Reading item) -> bool:
    return item is None

def worker(Reading item, channel[int64] done):
    if item is None:
        done <- 1
    else:
        done <- 0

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
    d["b"] = Measure(11)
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
    list[Reading] direct = [None]
    set_direct(direct, 17)
    dict[str, Reading] direct_bag = {}
    put_direct(direct_bag, 18)
    print(clobber(8))
    print(slots[0].read())
    print(bag["k"].read())
    print(kept[0].read())
    print(kept_kw["a"].read())
    print(direct[0].read())
    print(direct_bag["k"].read())

    # Every conformer shape stored by index widens to the interface.
    list[Reading] mixed = [None, None, None]
    mixed[0] = Measure(19)
    mixed[1] = Fixed(20)
    mixed[2] = Color.Green
    print(mixed[0].read() + mixed[1].read() + mixed[2].read())
    print(mixed)

    # A `None` interface crosses every by-value call boundary: an interface
    # method's parameter and return, a function value, a closure capture, a
    # lambda parameter and a `spawn` argument.
    Reading meter = Measure(3)
    print(meter.peer() is None)
    print(meter.same(None))
    print(meter.same(r))
    print(Fixed(4).peer().read())
    fn(Reading) -> int64 f = ignore
    print(f(None))
    fn(Reading) -> bool g = is_none
    print(g(r))
    fn() -> bool captured = lambda: r is None
    print(captured())
    fn(Reading) -> bool h = lambda x: x is None
    print(h(None))
    auto done = channel[int64]()
    spawn worker(None, done)
    print(<-done)

    # `Optional[Reading]` keeps its own None path.
    Optional[Reading] o = None
    print(o.is_none())

    # A `None` TextWriter means standard output, as in Python.
    TextWriter out = None
    print("to stdout", file=out)
    print("flushed", file=out, flush=True)
