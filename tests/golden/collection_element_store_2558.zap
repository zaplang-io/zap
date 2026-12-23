# Golden fixture: an integer stored into a float64 element widens at every
# store site, and a bare payload added to a set[Optional[T]] is wrapped in
# Some (#2558). Before, append / set.add / heap.push / oset.add / sliced
# stores of an int into a float collection failed in lowering.
def main():
    int64 n = 3
    list[float64] xs = []
    xs.append(1)
    xs.append(n)
    xs[0:0] = [5, n]
    xs.insert(0, 7)
    print(len(xs))
    print(xs[0] + 0.5)
    print(xs[1] + 0.25)
    print(xs[4] / 2)

    set[float64] s = set[float64]()
    s.add(1)
    s.add(n)
    s.update([4, 1])
    print(len(s))
    print(1 in s, 3.0 in s, n in s, 2 in s)
    s.remove(n)
    s.discard(4)
    print(len(s), n in s)

    oset[float64] o = oset[float64]()
    o.add(2)
    o.add(n)
    o.add(2.0)
    print(len(o), o.get(1) / 2, o.contains(2))

    auto h = heap[float64]([])
    h.push(n)
    h.push(1)
    h.push(2.5)
    print(h.peek())
    print(h.pushpop(0))
    print(h.replace(9))
    print(h.pop(), h.pop())

    set[Optional[int64]] so = set[Optional[int64]]()
    so.add(1)
    so.add(None)
    so.update([1, 2])
    print(len(so), 2 in so, None in so, 5 in so)

    auto ys = [0]
    ys.append(n)
    print(ys[1] + 1)
