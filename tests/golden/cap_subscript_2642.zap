# Golden fixture: subscript load `c[i]`, store `c[i] = v`, `c[i] OP= v` and
# `del c[i]` across every receiver shape of the capability table
# (zaplang-io/zap#2642, decisions/lang/2637-capability-table.md).
#
# Sema and lowering read one table (`zapc_sema_types::cap`) for these three
# rows. This pins the runtime value of every `Lower` cell, including the cells
# the table added: `q[i] OP= v` on a `deque`, `b[i] OP= v` on a `bytearray`, a
# chained `bytearray` store, and a store-only type (`__setitem__` without
# `__getitem__`). Every printed value is what CPython prints for the same
# program.


struct Grid:
    list[int64] xs

    def __getitem__(self, int64 i) -> int64:
        return self.xs[i]

    def __setitem__(self, int64 i, int64 v):
        self.xs[i] = v

    def __delitem__(self, int64 i):
        self.xs.pop(i)


struct Writer:
    list[int64] xs

    def __setitem__(self, int64 i, int64 v):
        self.xs[i] = v


def main():
    # --- load: every positional cell, negative indices count from the end
    list[int64] xs = [10, 20, 30]
    print(xs[0], xs[-1], xs[True])
    tuple[int64] vt = tuple[int64]([4, 5, 6])
    print(vt[1], vt[-1])
    deque[int64] q = deque[int64]([7, 8, 9])
    print(q[0], q[-1])
    str s = "héllo"
    print(s[1], s[-1])
    bytes b = b"AB"
    print(b[0], b[-1])
    bytearray ba = bytearray(b"ab")
    print(ba[0], ba[-1])
    auto r = range(10, 20, 3)
    print(r[1], r[-1])
    dict[str, int64] d = {"a": 1, "b": 2}
    print(d["a"], d["b"])
    auto t = (1, "two", 3.5)
    print(t[0], t[1], t[2])
    auto a = array[f64]([1.5, 2.5, 3.5])
    print(a[0], a[-1])
    auto m = array[i64]([[1, 2], [3, 4]])
    print(m[1, 0], m[0, 1])
    Grid g = Grid([1, 2, 3])
    print(g[0], g[2])
    uint64 u = uint64(1)
    print(xs[u])

    # --- store
    xs[0] = 11
    xs[-1] = 33
    print(xs[0], xs[1], xs[2])
    q[1] = 80
    print(q[1])
    d["c"] = 3
    print(d["c"])
    ba[0] = 65
    print(ba[0])
    a[1] = 9
    print(a[1])
    m[1, 1] = 40
    print(m[1, 1])
    g[1] = 20
    print(g[1])
    Writer w = Writer([0, 0])
    w[1] = 5
    print(w.xs[1])

    # --- chained store
    ba[0] = ba[1] = 66
    print(ba[0], ba[1])
    xs[0] = xs[1] = 7
    print(xs[0], xs[1])

    # --- augmented assignment: load + store of the same slot
    xs[2] += 1
    print(xs[2])
    d["a"] += 10
    print(d["a"])
    a[0] *= 2
    print(a[0])
    g[0] += 100
    print(g[0])
    q[0] += 5
    q[-1] *= 3
    print(q[0], q[1], q[2])
    ba[1] += 1
    print(ba[1])

    # --- del
    del xs[0]
    print(len(xs), xs[0])
    del d["b"]
    print(len(d))
    del q[0]
    print(len(q), q[0])
    del g[0]
    print(g[0])

    # --- the raising cells are catchable
    try:
        print(xs[5])
    except IndexError:
        print("IndexError list")
    try:
        print(d["zz"])
    except KeyError:
        print("KeyError dict")
    try:
        q[9] += 1
    except IndexError:
        print("IndexError deque aug")
    try:
        ba[0] += 300
    except ValueError:
        print("ValueError bytearray aug")
    try:
        del xs[9]
    except IndexError:
        print("IndexError del")
