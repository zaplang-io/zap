# Golden fixture: slice load `c[lo:hi:step]` and slice store `xs[lo:hi] = ys`
# across every receiver shape the capability table lowers
# (zaplang-io/zap#2643, decisions/lang/2637-capability-table.md).
#
# Sema and lowering read one table (`zapc_sema_types::cap`) for the slice rows.
# This pins the runtime value of every `Lower` cell — str (by codepoint),
# bytes, bytearray, list, tuple[T, ...], array (a view), a fixed tuple (fields
# chosen at compile time), and strview / bytesview sub-views — in every slice
# form: both bounds, a missing bound, negative bounds, a step, a negative step,
# out-of-range bounds, a literal `None` bound (#2661) and a zero step (a
# catchable ValueError). Every printed value is what CPython prints for the
# same program.


def tail[T](list[T] xs) -> list[T]:
    return xs[1:]


def text():
    str s = "héllo wörld"
    print(s[1:4], s[-5:], s[:2], s[6:])
    print(s[::-1])
    print(s[::3], s[-1:-4:-1])
    print(s[None:2], s[6:None], s[None:None:-2])
    print(len(s[20:]), len(s[4:1]), s[-100:2])
    print(s[True:3])


def byte_strings():
    bytes b = b"ABCDE"
    print(len(b[1:4]), b[1:4][0], b[::-1][0], b[None:2][1], b[-2:][0])
    print(len(b[::2]), b[::2][2], len(b[9:]))
    bytearray ba = bytearray(b"abcde")
    print(len(ba[1:]), ba[::-1][0], ba[-2:][0], ba[None:None:2][1])


def lists():
    list[int64] xs = [10, 20, 30, 40, 50]
    print(xs[1:3], xs[::-2], xs[-2:], xs[10:])
    print(xs[1:None], xs[None:2], xs[-100:1], xs[3:1])
    print(tail(xs), tail(["a", "b", "c"]))
    tuple[int64] vt = tuple[int64]([1, 2, 3, 4])
    tuple[int64] vs = vt[1:3]
    print(len(vs), vs[0], vs[1], vt[::-1][0], len(vt[None:None]))


def list_stores():
    list[int64] ys = [1, 2, 3, 4, 5]
    ys[1:3] = [9]
    print(ys)
    ys[::2] = [7, 7]
    print(ys)
    ys[None:1] = [0, 0]
    print(ys)
    ys[-1:] = []
    print(ys)
    ys[10:] = [8]
    print(ys)
    list[float64] fs = [1.0, 2.0]
    fs[1:] = [3, 4]
    print(fs)
    try:
        ys[::2] = [1]
    except ValueError:
        print("extended slice length mismatch")


def arrays():
    auto a = array[f64]([1.5, 2.5, 3.5, 4.5])
    print(len(a[1:3]), a[1:3][0], a[::-1][0], a[None:2][1], a[-2:][0])
    print(a[::2][1], len(a[10:]), a[1:None][2])
    auto m = array[i64]([[1, 2], [3, 4], [5, 6]])
    print(m[1:][0, 0], m[::-1][0, 1], m[:2].ndim)


def tuples():
    auto t = (1, "two", 3.5, 4)
    auto u = t[1:3]
    print(u[0], u[1], len(u))
    auto r = t[::-1]
    print(r[0], r[2], len(r))
    auto e = t[5:]
    print(len(e))
    auto w = t[-2:]
    print(w[0], w[1])
    auto k = t[::2]
    print(k[0], k[1])
    auto n = t[None:None:-2]
    print(n[0], n[1])


def views():
    str s = "héllo wörld"
    strview v = s.view()
    print(v[1:4].to_str(), len(v[6:]), v[None:2].to_str(), v[-5:].to_str())
    print(v[1:4:1].to_str(), v[6:][1:3].to_str(), len(v[20:]))
    bytes b = b"ABCDE"
    bytesview bv = b.view()
    print(
        len(bv[1:4]),
        bv[1:4].to_bytes()[0],
        bv[-2:].to_bytes()[0],
        len(bv[None:None]),
    )


def zero_steps():
    int64 z = 0
    try:
        print("abc"[::z])
    except ValueError:
        print("str step 0")
    try:
        print(len([1, 2][::z]))
    except ValueError:
        print("list step 0")
    try:
        print(len(b"ab"[::z]))
    except ValueError:
        print("bytes step 0")


def main():
    text()
    byte_strings()
    lists()
    list_stores()
    arrays()
    tuples()
    views()
    zero_steps()
