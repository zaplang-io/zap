# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 5 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
#
# The mutation rows of the capability table (epic zaplang-io/zap#2645,
# decisions/lang/2637-capability-table.md) for the byte and list sequences:
# `del b[i]` on a bytearray (#2669), slice assignment into a bytearray and a
# numeric array (#2671), an array region store through a slice axis (#2682) or
# a partial integer index (#2685), and `del c[a:b]` on a list / bytearray
# (#2683). Every printed line is what CPython / NumPy print for the same
# program (a bytearray is shown as `list(b)`, an array element by element).

# === case: array_region_store_2671 ===
# NumPy region stores: the region's shape never changes, a scalar fills it, an
# array broadcasts to it (a size-1 axis stretches, a leading size-1 axis is
# dropped), and any other shape raises ValueError. Values cast to the target
# dtype; an overlapping value reads the old elements.


def c0_main():
    auto a = array[i64]([1, 2, 3, 4, 5, 6])
    auto v = a[1:4]
    a[1:3] = array[i64]([9, 8])
    print(a[0], a[1], a[2], a[3], a[4], a[5], v[0], v[1])
    a[::2] = 0
    print(a[0], a[1], a[2], a[3], a[4], a[5])
    a[::-1] = array[i64]([1, 2, 3, 4, 5, 6])
    print(a[0], a[1], a[2], a[3], a[4], a[5])
    a[4:] = 7
    print(a[0], a[1], a[2], a[3], a[4], a[5])
    a[:] = 2.9
    print(a[0], a[5])
    a[10:] = 5
    a[2:2] = array[i64]([1])
    print(len(a), a[0], a[5])
    a[0:2] = array[i64]([[7, 8]])
    print(a[0], a[1], a[2])
    a[None:2] = True
    print(a[0], a[1], a[2])
    try:
        a[0:2] = array[i64]([1, 2, 3])
    except ValueError as e:
        print("ValueError", e)
    int64 zero = 0
    try:
        a[::zero] = 1
    except ValueError as e:
        print("ValueError", e)
    print(a[0], a[1], a[2], a[3], a[4], a[5])
    # Self-aliasing: the value is snapshotted before the store.
    auto b = array[i64]([1, 2, 3, 4, 5, 6])
    b[1:] = b[:-1]
    print(b[0], b[1], b[2], b[3], b[4], b[5])
    b[:] = b[::-1]
    print(b[0], b[1], b[2], b[3], b[4], b[5])
    # Dtype casts.
    auto f = array[f64]([0.5, 1.5, 2.5])
    f[0:2] = array[i64]([1, 2])
    print(f[0], f[1], f[2])
    f[1:] = 3
    print(f[0], f[1], f[2])
    auto bb = array[bool]([False, False, True])
    # Read through `sum` (the count of True): a bool element reads back as
    # an int in lowering but a bool in sema today (#2688).
    bb[0:2] = 0.5
    print(sum(bb), sum(bb[:1]), sum(bb[2:]))
    bb[1:] = 0
    print(sum(bb), sum(bb[:1]), sum(bb[2:]))
    auto u = array[u8]([1, 2, 3])
    u[0:2] = array[f64]([7.9, 250.0])
    print(u[0], u[1], u[2])
    # Runtime bounds.
    int64 lo = 1
    int64 st = 2
    auto c = array[i64]([0, 0, 0, 0, 0])
    c[lo::st] = array[i64]([4, 6])
    print(c[0], c[1], c[2], c[3], c[4])

    # N-D: a slice axis, a partial integer index, and both.
    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])
    m[:, 0] = array[i64]([7, 8])
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    m[0] = 0
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    m[1] = array[i64]([1, 2, 3])
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    m[:, 1:] = array[i64]([9, 9])
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    m[0:1, :] = array[i64]([[4, 5, 6]])
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    m[1, ::2] = array[i64]([0, 0])
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    m[0] += 1
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    m[:, 2] *= 2
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    m[0:2] = array[i64]([10, 20, 30])
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    m[:, :] = array[i64]([[1], [2]])
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    auto n = array[i64]([[0, 0, 0], [0, 0, 0]])
    m[0] = n[1] = 3
    print(m[0, 0], m[1, 0], n[0, 0], n[1, 2])
    try:
        m[:, 0] = array[i64]([1, 2, 3])
    except ValueError as e:
        print("ValueError", e)
    try:
        m[0] = array[i64]([[1, 2, 3], [4, 5, 6]])
    except ValueError as e:
        print("ValueError", e)
    try:
        m[:, 0:2] = array[i64]([1, 2, 3])
    except ValueError as e:
        print("ValueError", e)
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])


# === case: bytearray_del_2669 ===
# `del b[i]` removes one byte and shifts the tail left. Negative indices count
# from the end; an out-of-range index raises IndexError and leaves `b` intact.


def c1_main():
    bytearray b = bytearray(b"abcdef")
    del b[0]
    print(list(b))
    del b[-1]
    print(list(b))
    del b[len(b) - 1]
    print(list(b))
    del b[1]
    print(list(b))
    del b[-2]
    print(list(b), len(b))
    try:
        del b[1]
    except IndexError as e:
        print("IndexError", e)
    try:
        del b[-2]
    except IndexError as e:
        print("IndexError", e)
    print(list(b))
    uint8 u = uint8(0)
    del b[u]
    print(list(b), len(b))
    try:
        del b[-1]
    except IndexError as e:
        print("IndexError", e)
    try:
        del b[-2]
    except IndexError as e:
        print("IndexError", e)
    try:
        del b[0]
    except IndexError as e:
        print("IndexError", e)
    print(list(b), len(b))
    bytearray one = bytearray(b"z")
    del one[-1]
    print(len(one))
    # The header is shared: a second reference sees the deletion.
    bytearray s = bytearray(b"xyz")
    bytearray alias = s
    del s[1]
    print(list(alias))


# === case: bytearray_slice_store_2671 ===
# A unit slice splices (the bytearray grows or shrinks, an empty region
# inserts); an extended slice needs a same-length right-hand side. A bytes,
# bytearray or list[int] right-hand side, including `b` itself.


def c2_fresh() -> bytearray:
    return bytearray(b"abcdef")


def c2_main():
    bytearray b = c2_fresh()
    b[1:3] = b"XY"
    print(list(b))
    b = c2_fresh()
    b[1:3] = b"WXYZ"
    print(list(b), len(b))
    b = c2_fresh()
    b[1:5] = b"Q"
    print(list(b), len(b))
    b = c2_fresh()
    b[2:2] = bytearray(b"--")
    print(list(b))
    b = c2_fresh()
    b[4:1] = b"!"
    print(list(b))
    b = c2_fresh()
    b[:] = b""
    print(list(b), len(b))
    b = c2_fresh()
    b[-2:] = [1, 2, 3]
    print(list(b))
    b = c2_fresh()
    b[:-4] = []
    print(list(b))
    b = c2_fresh()
    b[100:] = b"+"
    print(list(b))
    b = c2_fresh()
    b[-100:1] = b"<"
    print(list(b))
    b = c2_fresh()
    b[None:2] = b"0"
    print(list(b))
    # Self-aliasing: the right-hand side is snapshotted first.
    b = c2_fresh()
    b[1:3] = b
    print(list(b), len(b))
    b = c2_fresh()
    b[:] = b
    print(list(b))
    b = c2_fresh()
    b[::2] = b[1::2]
    print(list(b))
    # Extended slices.
    b = c2_fresh()
    b[::2] = b"123"
    print(list(b))
    b = c2_fresh()
    b[::-1] = [1, 2, 3, 4, 5, 6]
    print(list(b))
    b = c2_fresh()
    b[4:0:-2] = bytearray(b"pq")
    print(list(b))
    b = c2_fresh()
    b[1:5:1] = b"S"
    print(list(b))
    b = c2_fresh()
    b[5:5:2] = b""
    print(list(b))
    try:
        b[::2] = b"12"
    except ValueError as e:
        print("ValueError", e)
    try:
        b[::-3] = b"123"
    except ValueError as e:
        print("ValueError", e)
    int64 zero = 0
    try:
        b[::zero] = b""
    except ValueError as e:
        print("ValueError", e)
    # Values outside 0..=255 raise ValueError and leave `b` intact; a zero
    # step is reported first, as CPython resolves the slice before the value.
    try:
        b[0:1] = [256]
    except ValueError as e:
        print("ValueError", e)
    try:
        b[0:1] = [1, -1]
    except ValueError as e:
        print("ValueError", e)
    try:
        b[::zero] = [300]
    except ValueError as e:
        print("ValueError", e)
    print(list(b))
    # Boundary byte values, and a list built at run time.
    b = c2_fresh()
    list[int64] ns = []
    for i in range(3):
        ns.append(i * 127)
    b[0:3] = ns
    print(list(b))
    b[3:] = [255, 0]
    print(list(b), len(b))
    # A runtime step and runtime bounds.
    int64 lo = 1
    int64 hi = -1
    int64 st = 2
    b = c2_fresh()
    b[lo:hi:st] = b"**"
    print(list(b))


# === case: list_slice_store_regress_1005 ===
# The list splice the bytearray store mirrors stays unchanged (#1005).


def c3_main():
    list[int64] xs = [1, 2, 3, 4, 5]
    xs[1:3] = [9]
    print(xs)
    xs[::2] = [7, 7]
    print(xs)
    xs[:] = xs
    print(xs)
    xs[len(xs):] = [0, 0]
    print(xs)
    try:
        xs[::2] = [1]
    except ValueError as e:
        print("ValueError", e)
    list[str] ws = ["a", "b", "c"]
    ws[0:2] = ["p", "q", "r"]
    print(ws)


# === case: slice_del_2683 ===
# `del c[lo:hi:step]` removes every selected element of a list or bytearray:
# a unit slice a contiguous range, an extended slice each selected index.
# There is no length rule; an empty selection is a no-op; a zero step raises.


def c4_main():
    list[int64] xs = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    del xs[0:2]
    print(xs)
    del xs[-2:]
    print(xs)
    del xs[::2]
    print(xs)
    del xs[5:1]
    print(xs)
    del xs[100:]
    print(xs)
    del xs[::-1]
    print(xs, len(xs))
    list[int64] ys = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    del ys[8:1:-3]
    print(ys)
    del ys[1:None]
    print(ys)
    int64 zero = 0
    try:
        del ys[::zero]
    except ValueError as e:
        print("ValueError", e)
    print(ys)
    list[str] ws = ["a", "b", "c", "d"]
    del ws[1:3]
    print(ws)
    del ws[:]
    print(ws, len(ws))
    ws.append("e")
    print(ws)
    bytearray b = bytearray(b"abcdefgh")
    del b[1:3]
    print(list(b))
    del b[::3]
    print(list(b))
    del b[-1:]
    print(list(b))
    del b[:0]
    print(list(b))
    del b[::-2]
    print(list(b))
    del b[:]
    print(list(b), len(b))
    b.extend(b"ok")
    print(list(b))
    try:
        del b[::zero]
    except ValueError as e:
        print("ValueError", e)
    int64 lo = 1
    int64 st = 2
    bytearray c = bytearray(b"0123456")
    del c[lo::st]
    print(list(c))


def main():
    print("== case: array_region_store_2671 ==")
    c0_main()
    print("== case: bytearray_del_2669 ==")
    c1_main()
    print("== case: bytearray_slice_store_2671 ==")
    c2_main()
    print("== case: list_slice_store_regress_1005 ==")
    c3_main()
    print("== case: slice_del_2683 ==")
    c4_main()
