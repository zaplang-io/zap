# Golden fixture: the collection-method argument forms sema now admits all
# run. dict.get(k, default) lowers its default as setdefault does (#2601): a
# bare None or payload fills an Optional value, an int widens into a float
# value, and a callable or lambda default is typed by the value type.
# list / deque count / index / remove probe an Optional list with None or a
# payload (#2615); a lambda is added to a set of fn (#2617); and
# list[tuple[A, B]]() is a list of the fixed tuple (#2618).
def inc(int64 x) -> int64:
    return x + 1


def main():
    int64 k = 2
    dict[str, Optional[int64]] o = {"a": 7}
    auto a = o.get("zz", None)
    auto b = o.get("zz", 5)
    auto c = o.get("a", 9)
    assert a.is_none()
    print(b.unwrap_or(0))
    print(c.unwrap_or(0))
    print(o.get("zz", k).unwrap_or(0))

    dict[str, Optional[str]] os = {}
    print(os.get("k", "dflt").unwrap_or("none"))
    print(os.get("k", None).is_none())

    dict[str, float64] fl = {"x": 1.5}
    print(fl.get("x", 1) + fl.get("y", 2))
    print(fl.get("y", k) / 4)

    dict[str, fn(int64) -> int64] fs = {"inc": inc}
    auto f = fs.get("inc", lambda x: x * 10)
    auto g = fs.get("none", lambda x: x * 10)
    auto h = fs.get("none", inc)
    print(f(1), g(1), h(1))

    list[Optional[int64]] l = [1, None, 3, None]
    print(l.count(None), l.count(1), l.count(k))
    print(l.index(None), l.index(3))
    l.remove(None)
    l.remove(1)
    print(len(l), l.count(None))

    auto q = deque[Optional[int64]]()
    q.append(None)
    q.append(4)
    q.append(None)
    print(q.count(None), q.index(4))
    q.remove(None)
    print(len(q), q.count(None))

    auto s = set[fn(int64) -> int64]()
    s.add(inc)
    s.add(lambda x: x + k)
    print(len(s), inc in s)

    auto t = list[tuple[str, int64]]()
    t.append(("a", 1))
    t.append(("b", 2))
    print(t[1][0], t[1][1] + t[0][1])
