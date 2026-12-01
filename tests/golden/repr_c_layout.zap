# Merged golden fixtures (zaplang-io/zap#2206): 3 cases, one compile+link+run
# cycle. Banner `== case: <stem> ==` localizes a diff; cases in sorted-stem order
# with cN_ symbol prefixes.
#
# `@repr(c)` C-ABI struct layout end-to-end (C FFI, FFI-2 / #542,
# docs/design/c-ffi.md §4). A `@repr(c)` struct is a C-ABI value aggregate:
# fields in declared order, the target datalayout's natural padding/alignment
# (LLVM's default non-packed struct layout IS the C ABI on x86-64 SysV /
# aarch64 AAPCS). These cases exercise the laid-out aggregate end-to-end —
# construct, read every field back (so the field offsets the datalayout computed
# are the ones used), mutate a field, and pass the whole aggregate BY VALUE —
# across mixed-width padding, a float field, and the I#173 bitfield path. (A
# `cptr` field has no constructible value until the FFI-3 call boundary, so its
# layout is pinned by the host IR test `repr_c_layout_542`; numeric sizeof/offset
# readouts await an FFI-3 boundary / a `size_of` surface.)

# === case: repr_c_bitfields ===
# A `@repr(c) value struct` of bitfields reuses the I#173 C-bitfield machinery:
# a single packed backing integer, no pointers. `@repr(c)` adds the C-ABI marker.
@repr(c)
value struct c0_Flags:
    uint8 lo: 3
    uint8 hi: 5


def c0_main():
    auto f = c0_Flags(lo=uint8(5), hi=uint8(20))
    print(f.lo)
    print(f.hi)
    auto g = c0_Flags(lo=uint8(7), hi=uint8(31))
    print(g.lo)
    print(g.hi)


# === case: repr_c_mixed_width ===
# Mixed-width fields the C ABI pads (`int8` then `int64` then `int16`), plus a
# `bool`. Every field reads back through its datalayout offset; the whole
# aggregate is also passed BY VALUE to a summing function, and a field is mutated.
@repr(c)
struct c1_Mixed:
    int8 a
    int64 b
    int16 c
    bool d


def c1_sum(c1_Mixed m) -> int64:
    return int64(m.a) + m.b + int64(m.c)


def c1_main():
    auto x = c1_Mixed(a=int8(1), b=int64(1000), c=int16(-5), d=True)
    print(x.a)
    print(x.b)
    print(x.c)
    print(x.d)
    print(c1_sum(x))
    x.a = int8(7)
    print(x.a)


# === case: repr_c_scalars ===
# A Timespec-shaped plain `@repr(c) struct` (no `value struct` keyword): a pair of
# `int64` plus a `float64`. Construct, read back, mutate a field.
@repr(c)
struct c2_Timespec:
    int64 tv_sec
    int64 tv_nsec
    float64 frac


def c2_main():
    auto t = c2_Timespec(tv_sec=10, tv_nsec=500, frac=0.5)
    print(t.tv_sec)
    print(t.tv_nsec)
    print(t.frac)
    t.tv_sec = 20
    print(t.tv_sec)


def main():
    print("== case: repr_c_bitfields ==")
    c0_main()
    print("== case: repr_c_mixed_width ==")
    c1_main()
    print("== case: repr_c_scalars ==")
    c2_main()
