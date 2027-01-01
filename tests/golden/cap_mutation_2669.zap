# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
#
# The mutation rows of the capability table (epic zaplang-io/zap#2645,
# decisions/lang/2637-capability-table.md) for the byte and list sequences:
# `del b[i]` on a bytearray (#2669), slice assignment into a bytearray (#2671)
# and `del c[a:b]` on a list / bytearray (#2683). Every printed line is what
# CPython prints for the same program (a bytearray is shown as `list(b)`).

# === case: bytearray_del_2669 ===
# `del b[i]` removes one byte and shifts the tail left. Negative indices count
# from the end; an out-of-range index raises IndexError and leaves `b` intact.


def c0_main():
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


def c1_fresh() -> bytearray:
    return bytearray(b"abcdef")


def c1_main():
    bytearray b = c1_fresh()
    b[1:3] = b"XY"
    print(list(b))
    b = c1_fresh()
    b[1:3] = b"WXYZ"
    print(list(b), len(b))
    b = c1_fresh()
    b[1:5] = b"Q"
    print(list(b), len(b))
    b = c1_fresh()
    b[2:2] = bytearray(b"--")
    print(list(b))
    b = c1_fresh()
    b[4:1] = b"!"
    print(list(b))
    b = c1_fresh()
    b[:] = b""
    print(list(b), len(b))
    b = c1_fresh()
    b[-2:] = [1, 2, 3]
    print(list(b))
    b = c1_fresh()
    b[:-4] = []
    print(list(b))
    b = c1_fresh()
    b[100:] = b"+"
    print(list(b))
    b = c1_fresh()
    b[-100:1] = b"<"
    print(list(b))
    b = c1_fresh()
    b[None:2] = b"0"
    print(list(b))
    # Self-aliasing: the right-hand side is snapshotted first.
    b = c1_fresh()
    b[1:3] = b
    print(list(b), len(b))
    b = c1_fresh()
    b[:] = b
    print(list(b))
    b = c1_fresh()
    b[::2] = b[1::2]
    print(list(b))
    # Extended slices.
    b = c1_fresh()
    b[::2] = b"123"
    print(list(b))
    b = c1_fresh()
    b[::-1] = [1, 2, 3, 4, 5, 6]
    print(list(b))
    b = c1_fresh()
    b[4:0:-2] = bytearray(b"pq")
    print(list(b))
    b = c1_fresh()
    b[1:5:1] = b"S"
    print(list(b))
    b = c1_fresh()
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
    b = c1_fresh()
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
    b = c1_fresh()
    b[lo:hi:st] = b"**"
    print(list(b))


# === case: list_slice_store_regress_1005 ===
# The list splice the bytearray store mirrors stays unchanged (#1005).


def c2_main():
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


def c3_main():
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
    print("== case: bytearray_del_2669 ==")
    c0_main()
    print("== case: bytearray_slice_store_2671 ==")
    c1_main()
    print("== case: list_slice_store_regress_1005 ==")
    c2_main()
    print("== case: slice_del_2683 ==")
    c3_main()
