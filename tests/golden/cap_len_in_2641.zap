# Golden fixture: `len(x)` and `x in c` across every receiver shape of the
# capability table (zaplang-io/zap#2641, decisions/lang/2637-capability-table.md).
#
# Sema and lowering read one table (`zapc_sema_types::cap`) for these two
# operations. This pins the runtime value of every `Lower` cell, including the
# cells the table added: `in` on a `range` (O(1) for an integer probe, #2650),
# a `bytearray` (#2650), a `strview` / `bytesview` (#2649), a variadic tuple
# (#2629), and a `list[complex]` (#2650). Every printed value is what CPython
# prints for the same program (with views as plain `str` / `bytes`).


struct Sized:
    int64 n

    def __len__(self) -> int64:
        return self.n


struct Bag:
    list[int64] xs

    def __contains__(self, int64 x) -> bool:
        return x in self.xs


enum Shape:
    Circle(float64 r)
    Square(float64 s)

    def __len__(self) -> int64:
        return 4


def lengths():
    str s = "héllo"
    strview v = s.view()
    bytes b = b"hello"
    bytesview bv = b.view()
    print(len(s), len(b"ab"), len(bytearray(b"abc")))
    print(len(v), len(bv))
    print(len([1, 2, 3]), len(tuple[int64]([1, 2])), len((1, "a", 2.0)))
    print(len({"a": 1}), len({1, 2}), len(range(2, 9, 3)), len(range(5, 0)))
    print(len(Sized(7)), len(Shape.Circle(1.0)))
    ValueError e = ValueError("bad")
    print(len(e))
    Optional[list[int64]] o = [1, 2]
    if o is not None:
        print(len(o), 2 in o, 5 not in o)


def text_membership():
    str h = "hello"
    strview hv = h.view()
    char c = h[1]
    print("ell" in h, "x" in h, "ll" not in h)
    print("ell" in hv, "xyz" in hv, "lo" not in hv)
    print(c in hv, c in h)
    print(hv in "say hello!", hv in "help")
    bytes b = b"hello"
    bytesview bv = b.view()
    print(b"ell" in bv, b"z" in bv, b"z" not in bv)
    print(104 in b, 0 in b, b"el" in b)
    auto ba = bytearray(b"abc")
    print(97 in ba, 100 in ba, 98 not in ba)
    ValueError e = ValueError("bad")
    print("ba" in e, "x" in e)


def range_membership():
    print(5 in range(10), 10 in range(10), -1 in range(10))
    print(4 in range(0, 10, 2), 5 in range(0, 10, 2), 10 in range(0, 10, 2))
    print(-3 in range(0, -10, -3), -4 in range(0, -10, -3), 0 in range(5, 0))
    print(999999999 in range(0, 1000000000), 1000000000 in range(0, 1000000000))
    print(2.0 in range(3), 2.5 in range(3))
    uint64 u = uint64(3)
    uint64 big = uint64(0) - uint64(1)
    print(u in range(5), big in range(-5, 5), big not in range(-5, 5))


def collection_membership():
    tuple[int64] t = tuple[int64]([1, 2, 3])
    print(2 in t, 7 in t, 7 not in t)
    list[complex] zs = [complex(1.0, 2.0)]
    print(complex(1.0, 2.0) in zs, complex(0.0, 0.0) in zs)
    print(1 in Bag([1, 2]), 3 in Bag([1, 2]))
    print(2 in (1, 2, 3), 0 < 1 in [1], 1 in [1] in [[1]])


def main():
    lengths()
    text_membership()
    range_membership()
    collection_membership()
