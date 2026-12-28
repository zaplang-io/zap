# Merged golden fixtures (zaplang-io/zap#2668, #2670, #2676, #2677, #2678): 5
# cases, one compile+link+run cycle. Banner `== case: <stem> ==` localizes a
# diff. Borrowed views on the capability table
# (decisions/lang/2668-view-index-slice-iter.md, epic #2645).
#
# Every printed value is what CPython prints for the same program with a
# `strview` read as the `str` it windows and a `bytesview` as the `bytes` it
# windows (`memoryview` for bytes indexing, iteration and `in`).

# === case: view_conversions_2678 ===
# `str(v)` / `bytes(v)` copy the view's window; `str` of a bytesview is the
# `b'…'` form `print` shows, as `str(bytes)` is.


def c0_main():
    str s = "héllo wörld"
    strview v = s.view(1, 8)
    print(str(v), len(str(v)), str(v) == v.to_str())
    print(str(v[2:]), str(v.view(0, 1)), str(s.view(4, 4)) == "")
    bytes b = bytes(v)
    print(len(b), b == "héllo wörld".encode()[1:10])
    bytes raw = b"hello world"
    bytesview w = raw.view(2, 9)
    print(bytes(w), len(bytes(w)), bytes(w) == w.to_bytes())
    print(str(w), str(w[::1]), str(raw.view(3, 3)))
    print(bytes(w[1:3]).hex(), str(bytes(w)) == str(w))


# === case: view_in_int_2677 ===
# `int in bytesview` is a byte-value probe over the window only (like
# `int in bytes`); a `bytes` / `bytesview` probe is still a subsequence search.
# A probe outside 0..=255 is False, as for Zap `bytes` today (CPython raises
# ValueError for both; tracked separately).


def c1_main():
    bytes raw = b"hello world"
    bytesview w = raw.view(2, 9)
    print(108 in w, 104 in w, 100 in w, 32 in w)
    print(104 not in w, 108 not in w)
    print(0 in w, 255 in w, 256 in w, -1 in w)
    uint8 o = 111
    int32 r = 114
    int64 n = 119
    print(o in w, r in w, n in w)
    print(b"llo" in w, b"he" in w, b"" in w, w[1:3] in w)
    bytesview empty = raw.view(4, 4)
    print(108 in empty, b"" in empty, 0 not in empty)
    bytes high = bytes([0, 128, 255])
    bytesview hv = high.view()
    print(0 in hv, 128 in hv, 255 in hv, 127 in hv)


# === case: view_index_2668 ===
# `v[i]`: a strview yields the `char` at a code-point index of its window, a
# bytesview the byte at a byte index of its window, as an `int64`. Negative
# indexes count from the window's end; out of range raises IndexError.


def c2_main():
    str s = "héllo wörld"
    strview v = s.view(1, 8)
    print(v[0], v[1], v[-1], v[-7], len(v))
    print(v[6], v[-2], v[True])
    int64 i = 3
    print(v[i], v[i - 4], v[int8(2)], v[uint8(4)], v[usize(5)])
    strview sub = v.view(3)
    print(sub[0], sub[-1], v[3:][1], s.view(7)[0])
    print(v[0] == "é", str(v[0]) + "!", v[0] == s[1])
    str emoji = "a😀b€"
    strview e = emoji.view()
    print(e[1], e[2], e[-1], e[3], len(e))
    bytes raw = b"hello world"
    bytesview w = raw.view(2, 9)
    print(w[0], w[1], w[-1], w[-7], len(w))
    print(w[i], w[i - 4], w[int32(2)], w[uint8(6)], w[True])
    print(raw.view(6)[0], w.view(2)[-1], w[1:][0] + 1)
    bytes high = bytes([0, 128, 255])
    bytesview hv = high.view()
    print(hv[0], hv[1], hv[2], hv[-1])
    for k in [7, -8, 100, -100]:
        try:
            print(v[k])
        except IndexError:
            print("strview index", k, "out of range")
        try:
            print(w[k])
        except IndexError:
            print("bytesview index", k, "out of range")
    str none = ""
    strview ev = none.view()
    try:
        print(ev[0])
    except IndexError:
        print("empty strview")
    bytesview ew = raw.view(5, 5)
    try:
        print(ew[-1])
    except IndexError:
        print("empty bytesview")


# === case: view_iter_2676 ===
# Iterating a view walks its window only: a strview yields `char`s, a
# bytesview `int64` bytes, as iterating the owning `str` / `bytes` does.


def c3_chars(strview v):
    for c in v:
        yield c


def c3_main():
    str s = "héllo wörld"
    strview v = s.view(1, 8)
    for c in v:
        print(c, end="|")
    print()
    print(list(v), len(list(v)))
    print([str(c) for c in v if c != "l"])
    print(sorted(v.view(0, 4)), len(set(v)))
    for i, c in enumerate(v.view(5)):
        print(i, c)
    for c in v:
        if c == "l":
            continue
        if c == "w":
            break
        print(c, end=",")
    print()
    for c in s.view(0, 2):
        print(c)
    print([c for c in c3_chars(s.view(8))])
    str none = ""
    for c in none.view():
        print("never", c)
    print(list(none.view()), list(s.view(3, 3)))
    bytes raw = b"hello world"
    bytesview w = raw.view(2, 9)
    for x in w:
        print(x, end=" ")
    print()
    print(list(w), sum(w), max(w), min(w))
    print([x - 32 for x in w if x != 32], sorted(w.view(0, 3)))
    print(bytes(list(w)) == w.to_bytes(), len(set(w)))
    for i, x in enumerate(w.view(4)):
        print(i, x)
    for x in raw.view(10, 11):
        print(x)
    print(list(raw.view(0, 0)), sum(raw.view(3, 3)))


# === case: view_stepped_slice_2670 ===
# A stepped slice of a view is an owned copy (`str` / `bytes`) of the
# selected elements of the window; a unit slice is still a sub-view. A zero
# step raises ValueError.


def c4_main():
    str s = "héllo wörld"
    strview v = s.view(1, 8)
    str t = v[::2]
    print(t, v[::-1], v[1::2], v[-1::-2], v[5:1:-1])
    print(v[None:None:-1], v[::3], v[::100], v[100::-1], len(v[4:1:2]))
    int64 k = -2
    print(v[::k], v[::-k], v[1:6:k], v[6:1:k])
    print(v[::2].upper(), v[::-1][0], len(v[::2]), v[::2] == "él ö")
    strview unit = v[1:3:1]
    print(unit.to_str(), v[::None].to_str(), v[2:].view(1).to_str())
    str emoji = "a😀b€c"
    strview e = emoji.view(1)
    print(e[::2], e[::-1], e[1::2], len(e[::-1]))
    bytes raw = b"hello world"
    bytesview w = raw.view(2, 9)
    bytes u = w[::2]
    print(u, w[::-1], w[1::2], w[-1::-2], w[5:1:-1])
    print(w[None:None:-1], w[::3], w[::100], len(w[4:1:2]))
    print(w[::k], w[::-k], w[1:6:k], w[::2][0], w[::-1].hex())
    print(raw.view(3, 3)[::-1], raw.view(3, 3)[::2])
    bytesview bunit = w[2:4:1]
    print(bunit.to_bytes(), w[::None].to_bytes())
    int64 z = 0
    try:
        print(v[::z])
    except ValueError:
        print("strview step 0")
    try:
        print(w[::z])
    except ValueError:
        print("bytesview step 0")
    try:
        print(v[1:3:z])
    except ValueError:
        print("strview step 0 with bounds")


def main():
    print("== case: view_conversions_2678 ==")
    c0_main()
    print("== case: view_in_int_2677 ==")
    c1_main()
    print("== case: view_index_2668 ==")
    c2_main()
    print("== case: view_iter_2676 ==")
    c3_main()
    print("== case: view_stepped_slice_2670 ==")
    c4_main()
