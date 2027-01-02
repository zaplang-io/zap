# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 7 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
#
# Capability-table epic zaplang-io/zap#2645, decisions/lang/2637-capability-table.md:
# slicing a range into a range (#2662) and rendering one (#2692); stores
# through an advanced subscript, with an index array mixed with other axes
# (#2686), a lone index array or mask (#2690), their `OP=` / chained forms
# (#2689), a mask with other axes (#2691), and a slice-expression index
# (#2696). The range lines are what CPython prints for the same program; the
# array lines are NumPy's (an array is shown element by element).

# === case: array_aug_store_2689 ===
# `a[sel] OP= v` is NumPy's `a[sel] = a[sel] OP v`: the selection is read once
# (a duplicate index is combined once), combined, and written back.


def c0_main():
    auto a = array[i64]([1, 2, 3, 4])
    auto ix = array[i64]([0, 2])
    a[ix] += 10
    print(a[0], a[1], a[2], a[3])
    a[array[i64]([1, 1, 1])] += 5
    print(a[0], a[1], a[2], a[3])
    auto mk = array[bool]([True, False, False, True])
    a[mk] *= 2
    print(a[0], a[1], a[2], a[3])
    a[ix] -= a[array[i64]([3, 1])]
    print(a[0], a[1], a[2], a[3])
    auto m = array[i64]([[1, 2, 3], [4, 5, 6], [7, 8, 9]])
    m[array[i64]([2, 0]), 1:] += array[i64]([100, 200])
    for i in range(3):
        print(m[i, 0], m[i, 1], m[i, 2])
    m[0, array[i64]([0, 2])] -= 1
    m[array[i64]([1])] *= 3
    for i in range(3):
        print(m[i, 0], m[i, 1], m[i, 2])
    auto f = array[f64]([1.0, 2.0, 3.0])
    f[array[i64]([0, 2])] /= 4.0
    print(f[0], f[1], f[2])
    # Chained stores through selections.
    auto b = array[i64]([0, 0, 0])
    auto c = array[i64]([0, 0, 0])
    b[array[i64]([0, 2])] = c[array[i64]([1])] = 7
    print(b[0], b[1], b[2], c[0], c[1], c[2])
    try:
        a[array[i64]([0, 9])] += 1
    except IndexError as e:
        print("IndexError", e)
    print(a[0], a[1], a[2], a[3])


# === case: array_fancy_store_2686 ===
# An index array mixed with other axes: the selected elements are the ones a
# read of the same subscript returns, in order. A scalar fills them; an array
# broadcasts to the selection's shape; a mismatch is NumPy's ValueError.


def c1_main():
    auto m = array[i64]([[1, 2], [3, 4]])
    auto ix = array[i64]([0])
    m[ix, 0:1] = 5
    print(m[0, 0], m[0, 1], m[1, 0], m[1, 1])
    auto n = array[i64]([[1, 2, 3], [4, 5, 6], [7, 8, 9]])
    n[array[i64]([2, 0]), 1:3] = array[i64]([[10, 11], [12, 13]])
    for i in range(3):
        print(n[i, 0], n[i, 1], n[i, 2])
    auto p = array[i64]([[1, 2, 3], [4, 5, 6], [7, 8, 9]])
    p[array[i64]([0, 1]), 0:2] = array[i64]([7, 8])
    p[array[i64]([2]), ::2] = array[i64]([0])
    for i in range(3):
        print(p[i, 0], p[i, 1], p[i, 2])
    auto q = array[i64]([[1, 2, 3], [4, 5, 6], [7, 8, 9]])
    q[0, array[i64]([2, 0])] = array[i64]([8, 9])
    q[array[i64]([1, 2]), 1] = 0
    q[:, array[i64]([-1])] = array[i64]([[-1], [-2], [-3]])
    for i in range(3):
        print(q[i, 0], q[i, 1], q[i, 2])
    auto r = array[i64]([[1, 2, 3], [4, 5, 6], [7, 8, 9]])
    r[array[i64]([0, 1, 2]), array[i64]([2, 1, 0])] = array[i64]([70, 80, 90])
    r[array[i64]([[0], [2]]), array[i64]([0, 2])] = 0
    for i in range(3):
        print(r[i, 0], r[i, 1], r[i, 2])
    # Separated index arrays put the index shape first (NumPy's rule).
    auto t = array[i64]([[[0, 1], [2, 3], [4, 5]], [[6, 7], [8, 9], [10, 11]]])
    auto got = t[array[i64]([0, 1]), 1:3, array[i64]([1, 0])]
    print(got.shape[0], got.shape[1], got[0, 0], got[0, 1], got[1, 0], got[1, 1])
    t[array[i64]([0, 1]), 1:3, array[i64]([1, 0])] = array[i64]([[-1, -2], [-3, -4]])
    print(t[0, 1, 1], t[0, 2, 1], t[1, 1, 0], t[1, 2, 0], t[0, 0, 0], t[1, 0, 1])
    # A view target writes its base.
    auto base = array[i64]([1, 2, 3, 4, 5])
    auto v = base[::2]
    v[array[i64]([0, 1])] = 9
    print(base[0], base[1], base[2], base[3], base[4])
    auto s = array[i64]([[1, 2, 3], [4, 5, 6], [7, 8, 9]])
    try:
        s[array[i64]([0, 1]), 0:2] = array[i64]([1, 2, 3])
    except ValueError as e:
        print("ValueError", e)
    try:
        s[array[i64]([0, 1]), 0:2] = array[i64]([[1, 2], [3, 4], [5, 6]])
    except ValueError as e:
        print("ValueError", e)
    try:
        s[array[i64]([0, 5]), 0:2] = 1
    except IndexError as e:
        print("IndexError", e)
    try:
        s[array[i64]([0]), 3] = 1
    except IndexError as e:
        print("IndexError", e)
    int64 zero = 0
    try:
        s[array[i64]([0]), ::zero] = 1
    except ValueError as e:
        print("ValueError", e)
    for i in range(3):
        print(s[i, 0], s[i, 1], s[i, 2])


# === case: array_lone_store_2690 ===
# A lone index array or mask: NumPy broadcasting, the value read before any
# write, the last write winning on a duplicate, every index checked first, and
# NumPy's dtype casts.


def c2_main():
    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])
    m[array[i64]([0, 1])] = array[i64]([9, 8, 7])
    print(m[0, 0], m[0, 1], m[0, 2], m[1, 0], m[1, 1], m[1, 2])
    auto a = array[i64]([1, 2, 3])
    a[array[i64]([1, 2, 0])] = a
    print(a[0], a[1], a[2])
    auto b = array[i64]([1, 2, 3])
    b[array[i64]([0, 0, 1])] = array[i64]([10, 20, 30])
    print(b[0], b[1], b[2])
    b[array[i64]([-1, -3])] = 0
    print(b[0], b[1], b[2])
    auto c = array[i64]([1, 2, 3])
    try:
        c[array[i64]([0, 3])] = 9
    except IndexError as e:
        print("IndexError", e)
    try:
        c[array[i64]([0, -4])] = array[i64]([7, 8])
    except IndexError as e:
        print("IndexError", e)
    print(c[0], c[1], c[2])
    c[array[i64]([1])] = 7.9
    print(c[0], c[1], c[2])
    auto f = array[f64]([0.5, 1.5, 2.5])
    f[array[i64]([0, 2])] = array[i64]([4, 5])
    print(f[0], f[1], f[2])
    auto z = array[complex]([1j, 2j])
    z[array[i64]([1])] = 1.5
    print(str(z[1]), z.size)
    # A mask: broadcast to every selected row, and an overlapping value.
    auto mm = array[i64]([[1, 2], [3, 4], [5, 6]])
    auto keep = array[bool]([True, False, True])
    mm[keep] = array[i64]([0, -1])
    print(mm[0, 0], mm[0, 1], mm[1, 0], mm[1, 1], mm[2, 0], mm[2, 1])
    auto d = array[i64]([1, 2, 3])
    d[array[bool]([False, True, True])] = d[:2]
    print(d[0], d[1], d[2])
    d[d > 1] = 0
    print(d[0], d[1], d[2])
    try:
        d[array[bool]([True, False, True])] = array[i64]([1, 2, 3])
    except ValueError as e:
        print("ValueError", e)
    # An empty selection takes anything that broadcasts to (0,).
    auto e0 = array[i64]([1, 2, 3])
    auto none = e0[e0 > 5]
    e0[e0 > 5] = 9
    e0[e0 > 5] = none
    print(e0[0], e0[1], e0[2], none.size)


# === case: array_mask_check_2691 ===
# A mask combined with other axes must match the axes it consumes.


def c3_main():
    auto m = array[i64]([[1, 2, 3], [4, 5, 6], [7, 8, 9]])
    m[array[bool]([True, False, True]), 0] = 0
    m[0:2, array[bool]([False, True, True])] = array[i64]([[-1, -2], [-3, -4]])
    for i in range(3):
        print(m[i, 0], m[i, 1], m[i, 2])
    auto sel = m[array[bool]([False, True, True]), 2]
    print(sel.size, sel[0], sel[1])
    try:
        m[array[bool]([True, False]), 0] = 5
    except IndexError as e:
        print("IndexError", e)
    try:
        print(m[0, array[bool]([True, True, True, True])].size)
    except IndexError as e:
        print("IndexError", e)
    for i in range(3):
        print(m[i, 0], m[i, 1], m[i, 2])


# === case: array_slice_expr_index_2696 ===
# A slice of an index array used as an index is that index array, not an axis
# slice of the target.


def c4_main():
    auto a = array[i64]([10, 20, 30, 40])
    auto ix = array[i64]([3, 0])
    auto g = a[ix[0:1]]
    print(g.size, g[0])
    a[ix[0:1]] = 9
    print(a[0], a[1], a[2], a[3])
    a[ix[::-1]] = array[i64]([1, 2])
    print(a[0], a[1], a[2], a[3])
    auto m = array[i64]([[1, 2], [3, 4]])
    auto jx = array[i64]([1, 0])
    auto col = m[jx[1:], 1]
    print(col.size, col[0])
    m[jx[1:], 1] = 0
    print(m[0, 0], m[0, 1], m[1, 0], m[1, 1])
    # A strided index view mixed with other axes reads its own elements.
    auto n = array[i64]([[1, 2], [3, 4], [5, 6]])
    auto kx = array[i64]([0, 1, 2])
    auto rows = n[kx[::-2], 0:1]
    print(rows.shape[0], rows.shape[1], rows[0, 0], rows[1, 0])
    n[kx[::-2], 1] += 10
    n[kx[1::-1], 0:1] = array[i64]([[-1], [-2]])
    print(n[0, 0], n[0, 1], n[1, 0], n[1, 1], n[2, 0], n[2, 1])


# === case: range_render_2692 ===
# A range renders as CPython's `range(start, stop[, step])` everywhere.


def c5_main():
    auto r = range(0, 20, 2)
    print(r)
    print(range(5), range(-3, 4), range(5, 0), range(7, 8, -100))
    print(str(r), repr(range(3)), ascii(range(1, 2)))
    print(f"[{r}] [{range(4)}]")
    str s = str(range(0, 7, 2))
    print(s, len(s))
    list[range] ls = [range(3), range(1, 9, 2)]
    print(ls)
    auto t = (range(2), 1)
    print(t)
    dict[str, range] d = {"k": range(0, 10, 5)}
    print(d)


# === case: range_slice_2662 ===
# A range slice is a new range (CPython's compute_slice): lazy, printed like
# CPython, and read by every range row.


def c6_main():
    auto r = range(0, 20, 2)
    print(r[1:4], r[::-1], r[2:], r[:3], r[::3], r[-3:-1])
    print(r[5:1:-2], r[100:], r[-100:100], r[::-100], r[1:1], r[4:2])
    print(range(10)[2:8:2], range(10)[::-1], range(10)[-1:-11:-1])
    print(range(20, 0, -3)[1::2], range(20, 0, -3)[::-1], range(-5, 5, 2)[::-2])
    print(range(0)[::-1], range(5, 5)[1:], range(7, 8, -100)[:])
    print(r[None:None:None], r[None:3], r[:None:-1])
    # Slices of slices.
    auto s = r[1:8][::-2][1:]
    print(s, len(s), s[0], s[-1], 4 in s, 14 in s, 10 in s)
    for x in s:
        print(x)
    print(list(r[::-3]), sum(r[1:4]), list(range(10)[3:0:-1]))
    # Dynamic bounds and a range-typed result.
    int64 lo = 1
    int64 hi = -1
    int64 st = 3
    range u = r[lo:hi:st]
    print(u, len(u), list(u))
    range w = range(10)[lo:][::st][::-1]
    print(w, list(w))
    int64 zero = 0
    try:
        print(r[::zero])
    except ValueError as e:
        print("ValueError", e)
    # Bounds near the int64 edges: a result bound outside int64 is an
    # OverflowError (CPython has no such limit).
    auto edge = range(
        -9223372036854775807 - 1,
        9223372036854775807,
        9223372036854775807,
    )
    print(len(edge), edge[0:2], edge[2:0:-1])
    try:
        print(edge[::-1])
    except OverflowError as e:
        print("OverflowError", e)


def main():
    print("== case: array_aug_store_2689 ==")
    c0_main()
    print("== case: array_fancy_store_2686 ==")
    c1_main()
    print("== case: array_lone_store_2690 ==")
    c2_main()
    print("== case: array_mask_check_2691 ==")
    c3_main()
    print("== case: array_slice_expr_index_2696 ==")
    c4_main()
    print("== case: range_render_2692 ==")
    c5_main()
    print("== case: range_slice_2662 ==")
    c6_main()
