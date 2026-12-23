# A bare payload into a nested Optional is wrapped once per layer (#2568).
interface Reading:
    def read(self) -> int64

struct R:
    int64 n

    def read(self) -> int64:
        return self.n

struct Box:
    Optional[Optional[int64]] v

value struct Cell:
    Optional[Optional[int64]] v = None

def show(Optional[Optional[int64]] v) -> str:
    if v.is_none():
        return "None"
    Optional[int64] inner = v.unwrap()
    if inner.is_none():
        return "Some(None)"
    return f"Some(Some({inner.unwrap()}))"

def show3(Optional[Optional[Optional[int64]]] v) -> str:
    if v.is_none():
        return "None"
    return f"Some({show(v.unwrap())})"

def take(Optional[Optional[int64]] v = None) -> str:
    return show(v)

def with_default(Optional[Optional[int64]] v = 5) -> str:
    return show(v)

def ret_bare() -> Optional[Optional[int64]]:
    return 7

def ret_none() -> Optional[Optional[int64]]:
    return None

def ret_inner_none() -> Optional[Optional[int64]]:
    Optional[int64] inner = None
    return Optional.Some(inner)

def good(str s) -> int64:
    return len(s)

def call_cb(Optional[Optional[fn(str) -> int64]] cb = None) -> int64:
    if cb.is_none():
        return -1
    Optional[fn(str) -> int64] inner = cb.unwrap()
    if inner.is_none():
        return -2
    fn(str) -> int64 f = inner.unwrap()
    return f("hello")

def read_nested(Optional[Optional[Reading]] r = None) -> int64:
    if r.is_none():
        return -1
    Optional[Reading] inner = r.unwrap()
    if inner.is_none():
        return -2
    return inner.unwrap().read()

def nested_iface(Reading r) -> Optional[Optional[Reading]]:
    return Optional.Some(Optional.Some(r))

def wrap_optional_iface(Optional[Reading] a) -> Optional[Optional[Reading]]:
    return Optional.Some(a)

def main():
    # parameters, keyword arguments and defaults
    print(take(5))
    print(take(v=6))
    print(take())
    print(take(None))
    print(with_default())
    # typed binding and reassignment
    Optional[Optional[int64]] x = 8
    print(show(x))
    x = 9
    print(show(x))
    x = None
    print(show(x))
    # returns
    print(show(ret_bare()))
    print(show(ret_none()))
    print(show(ret_inner_none()))
    # collection elements
    list[Optional[Optional[int64]]] xs = [1, None]
    xs.append(2)
    xs[1] = 3
    for item in xs:
        print(show(item))
    dict[str, Optional[Optional[int64]]] d = {"a": 4}
    d["b"] = 5
    print(show(d["a"]))
    print(show(d["b"]))
    # constructor fields and field assignment
    Box b = Box(v=10)
    print(show(b.v))
    b.v = 11
    print(show(b.v))
    auto c = Cell(v=12)
    print(show(c.v))
    print(show(Cell().v))
    # other payload kinds
    Optional[Optional[str]] s = "hi"
    print(s.unwrap().unwrap())
    Optional[Optional[float64]] fl = 2
    print(fl.unwrap().unwrap() == 2.0)
    print(call_cb(good))
    print(call_cb())
    print(read_nested(R(n=13)))
    print(read_nested())
    print(nested_iface(R(n=14)).unwrap().unwrap().read())
    print(wrap_optional_iface(None).is_some())
    print(wrap_optional_iface(None).unwrap().is_none())
    Reading rr = R(n=15)
    print(wrap_optional_iface(Optional.Some(rr)).unwrap().unwrap().read())
    # deeper nesting
    Optional[Optional[Optional[int64]]] t = 16
    print(show3(t))
    print(show3(None))
    # explicit forms are unchanged
    Optional[Optional[int64]] e = Optional.Some(Optional.Some(17))
    print(show(e))
