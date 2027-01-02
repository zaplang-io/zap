# Merged golden fixtures (zaplang-io/zap#2667, #2672, #2679, #2699, #2700): 5
# cases, one compile+link+run cycle. Banner `== case: <stem> ==` localizes a
# diff. Membership and fixed-tuple constants on the capability table
# (decisions/lang/2667-array-in-tuple-constants.md, epic #2645).
#
# Every printed value is what CPython prints for the same program, with an
# `array` read as a NumPy `ndarray` (`x in a` is `(a == x).any()`) and a
# `bytesview` as the `bytes` it windows.

# === case: array_in_2667 ===
# `x in a` on a numeric array is NumPy's `(a == x).any()` over every element
# of every axis: an integer, float or bool probe compares by value after the
# usual numeric promotion; NaN is never found; -0.0 equals 0.0.


def c0_main():
    array[i64] a = array[i64]([1, 2, 3])
    print(2 in a, 4 in a, 0 in a, -1 in a, 2 not in a, 4 not in a)
    print(2.0 in a, 2.5 in a, True in a, False in a)
    int64 n = 3
    print(n in a, n + 1 in a, int8(1) in a, uint64(3) in a, uint8(2) in a)
    array[f64] f = array[f64]([1.5, -0.0, 3.0])
    print(1.5 in f, 3 in f, 0.0 in f, -0.0 in f, 0 in f, 2 in f)
    float64 nan = float("nan")
    array[f64] fnan = array[f64]([nan, 1.0])
    print(nan in fnan, 1 in fnan, nan not in fnan)
    array[f32] h = array[f32]([0.5, 2.0])
    print(0.5 in h, float32(2.0) in h, 2 in h, 0.25 in h)
    array[i64] empty = array[i64]([])
    print(0 in empty, 0 not in empty, 0.0 in empty)
    auto m = array[i64]([1, 2, 3, 4, 5, 6]).reshape(2, 3)
    print(6 in m, 4 in m, 7 in m, 0 not in m)
    print(2 in m[1], 5 in m[1], 3 in m[:, 2], 1 in m[:, 2])
    auto v = array[i64]([1, 2, 3, 4, 5])[::2]
    print(1 in v, 2 in v, 5 in v, 4 not in v)
    array[u8] u = array[u8]([0, 255])
    print(255 in u, 256 in u, -1 in u, 0 in u, -1 not in u)
    uint64 top = uint64(0) - uint64(1)
    array[u64] big = array[u64]([0])
    big[0] = top
    print(top in big, -1 in big, 1 in big)
    array[i8] s = array[i8]([-128, 127])
    print(-128 in s, 127 in s, 128 in s, 0 in s)
    array[bool] b = array[bool]([True, True])
    print(True in b, False in b, 1 in b, 0 in b, 1.0 in b)
    auto mask = a > 1
    print(True in mask, False in mask)
    if 3 in a and 9 not in a:
        print("both")


# === case: byte_probe_range_2679 ===
# An integer byte probe outside 0..=255 raises a catchable ValueError on bytes,
# bytearray and bytesview alike, also when the container is empty; an in-range
# probe is a byte-value scan.


def probe_bytes(bytes c, int64 x) -> str:
    try:
        return str(x in c)
    except ValueError as e:
        return "ValueError: " + str(e)


def probe_bytearray(bytearray c, int64 x) -> str:
    try:
        return str(x not in c)
    except ValueError as e:
        return "ValueError: " + str(e)


def probe_view(bytesview c, int64 x) -> str:
    try:
        return str(x in c)
    except ValueError as e:
        return "ValueError: " + str(e)


def c1_main():
    bytes raw = b"\x00ab\xff"
    bytearray ba = bytearray(raw)
    bytesview w = raw.view(1, 4)
    for x in [-1, 0, 97, 255, 256, 1000, -9223372036854775807]:
        print(x, probe_bytes(raw, x), probe_bytearray(ba, x), probe_view(w, x))
    print(probe_bytes(b"", 256), probe_bytearray(bytearray(b""), -1))
    print(probe_view(raw.view(2, 2), 256), probe_view(raw.view(2, 2), 0))
    try:
        print(uint64(256) in raw)
    except ValueError:
        print("uint64 256 ValueError")
    try:
        print(int16(-1) in ba)
    except ValueError:
        print("int16 -1 ValueError")
    print(uint8(255) in raw, uint8(0) in w, uint8(97) not in ba)


# === case: bytes_like_in_2700 ===
# Every bytes-like container takes every bytes-like subsequence probe (the
# empty probe is always found), and a bool is the byte value 0 or 1.


def c2_main():
    bytes b = b"hello"
    bytearray ba = bytearray(b"hello")
    bytes raw = b"xhelloy"
    bytesview v = raw.view(1, 6)
    bytearray ell = bytearray(b"ell")
    bytesview lo = raw.view(4, 6)
    print(ell in b, lo in b, b"he" in ba, ell in ba, lo in ba)
    print(ell in v, lo in v, b"he" in v, b"xh" in v, b"oy" in v)
    print(bytearray(b"") in b, raw.view(3, 3) in ba, b"" in v)
    print(bytearray(b"xyz") in b, b"hex" in ba, bytearray(b"y") in v)
    print(ell not in b, b"zz" not in ba, lo not in v)
    print(ba in b, b in ba, v in b, v in ba, ba in v)
    bytes bits = b"\x00\x01"
    print(True in bits, False in bits, True in bytearray(b"\x00"))
    print(False in raw.view(0, 0), True in bits.view(1, 2), True not in bits)


# === case: tuple_index_2699 ===
# A fixed-tuple index is any folded constant: a negative index counts from
# the end, `True` / `False` are 1 / 0, and `len(t)` is the tuple's arity.


def last_of((int64, str, float64) p) -> float64:
    return p[len(p) - 1]


def c3_main():
    auto t = (1, "a", 2.5, True)
    print(t[-1], t[-2], t[-3], t[-4])
    print(t[True], t[False], t[1 + 1], t[3 - 1], t[7 % 4])
    print(t[len(t) - 1], t[-len(t)], t[len(t) // 2], t[2 ** 1])
    print(t[-1], t[+1], t[0x2])
    float64 x = t[-2]
    str s = t[True]
    print(x + 1.0, s + "!")
    print(last_of((7, "z", 9.5)))
    auto single = (42,)
    print(single[-1], single[len(single) - 1], single[False])


# === case: tuple_slice_const_2672 ===
# A fixed-tuple slice bound is any folded constant; the result holds exactly
# the sliced field types, in Python's order.


def c4_main():
    auto t = (1, "a", 2.5, True)
    auto r = t[True:]
    print(len(r), r[0], r[1], r[2])
    auto u = t[len(t) - 2:]
    print(len(u), u[0], u[1])
    auto w = t[::-(1 + 1)]
    print(len(w), w[0], w[1])
    auto q = t[-7 // 2:len(t) - 1]
    print(len(q), q[0], q[-1])
    auto e = t[len(t):]
    print(len(e))
    auto f = t[False:True]
    print(len(f), f[0])
    auto g = t[::len(t) - 2]
    print(len(g), g[0], g[1])
    auto h = t[7 % 3:2 ** 2]
    print(len(h), h[0], h[-1])
    str a = r[0]
    float64 b = u[0]
    print(a * 2, b * 2.0)
    auto empty = ()
    print(len(empty[len(empty):]), len(empty[-1:]))


def main():
    print("== case: array_in_2667 ==")
    c0_main()
    print("== case: byte_probe_range_2679 ==")
    c1_main()
    print("== case: bytes_like_in_2700 ==")
    c2_main()
    print("== case: tuple_index_2699 ==")
    c3_main()
    print("== case: tuple_slice_const_2672 ==")
    c4_main()
