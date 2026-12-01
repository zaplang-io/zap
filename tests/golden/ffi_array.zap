# Golden fixture: FFI numeric-`array` (ptr, len) marshalling (#2237, epic #539).
#
# A merged positive fixture (#2206): one program, one compile/link/run, each case
# prints a `== case: <stem> ==` banner (stems sorted). Every case is deterministic
# under BOTH collectors (gc-immix + gc-boehm), so the output is identical whichever
# the CI matrix builds. The GC-timing-sensitive invariant (a pinned array's data
# buffer stays at a stable address and intact across a forced evacuation) lives in
# the immix-only runtime self-test (`zap_ffi_array_pin_selftest`, driven from
# crates/ir/tests); this fixture exercises the user-facing borrow end to end.
#
# `with pin(xs) as p:` borrows a CONTIGUOUS numeric array's own element buffer as
# `(p.ptr, p.len)` — no copy — where `p.ptr` is the first element's base (typed by
# the `extern` decl) and `p.len` is the ELEMENT count (product of all dims). A C
# library may read AND write that buffer in place; a non-contiguous/strided array
# is rejected with a catchable `ValueError`.
#
# The `zap_ffitest_sum_*` / `scal_f64` / `complex_checksum` C shims are compiled
# into the runtime (zaprt.c), declared here via `extern "c"`:
#   - borrow_<dtype> : a contiguous array[<dtype>] of each supported dtype borrows
#                      correctly and C reads back the right element-typed values.
#   - borrow_complex : a contiguous array[complex128] borrows as `(ptr, len)` and a
#                      C `double _Complex *` reads back a per-lane-weighted checksum
#                      equal to the Zap-side value — a byte-identity proof that the
#                      in-array `(re, im)` f64-pair layout matches C99 `double
#                      _Complex` (#2247, lifting the former #2237/ZAP5156 deferral).
#   - contiguous_window : a unit-step slice window (off != 0, still contiguous)
#                      borrows its sub-range.
#   - empty          : a zero-length (contiguous) view pins nothing — NULL ptr, 0.
#   - len_count      : `p.len` is the total element count of an N-D array, not dims[0].
#   - multidim_flat  : a contiguous 2-D array hands C its row-major flattened buffer.
#   - strided_rejected : a stepped view (`a[::2]`) raises a catchable ValueError.
#   - writeback      : C writes through `p.ptr` (BLAS scal); the mutation is visible
#                      on the Zap array after the region (borrow, not copy).

extern "c":
    def zap_ffitest_sum_f64(cptr[cvoid] p, int64 n) -> float64
    def zap_ffitest_sum_f32(cptr[cvoid] p, int64 n) -> float32
    def zap_ffitest_sum_i64(cptr[cvoid] p, int64 n) -> int64
    def zap_ffitest_sum_i32(cptr[cvoid] p, int64 n) -> int64
    def zap_ffitest_sum_i16(cptr[cvoid] p, int64 n) -> int64
    def zap_ffitest_sum_i8(cptr[cvoid] p, int64 n) -> int64
    def zap_ffitest_sum_u64(cptr[cvoid] p, int64 n) -> int64
    def zap_ffitest_sum_u32(cptr[cvoid] p, int64 n) -> int64
    def zap_ffitest_sum_u16(cptr[cvoid] p, int64 n) -> int64
    def zap_ffitest_sum_u8(cptr[cvoid] p, int64 n) -> int64
    def zap_ffitest_scal_f64(cptr[cvoid] p, int64 n, float64 k) -> int64
    def zap_ffitest_complex_checksum(cptr[cvoid] p, int64 n) -> float64

def main():
    print("== case: borrow_bool ==")
    auto c0_a = array[bool]([1, 0, 1, 1, 0, 1])  # stored as 0/1 bytes; 4 set
    with pin(c0_a) as c0_p:
        print(zap_ffitest_sum_u8(c0_p.ptr, c0_p.len), c0_p.len)  # 4 6

    print("== case: borrow_complex ==")
    # complex128 element = two contiguous f64 lanes (re, im), byte-identical to C99
    # `double _Complex`. checksum = sum(re[i]*(i+1) + im[i]*100*(i+1)):
    #   1*1 + 2*100 + 3*2 + 4*200 = 1007.0
    auto c18_a = array[complex]([complex(1.0, 2.0), complex(3.0, 4.0)])
    with pin(c18_a) as c18_p:
        print(zap_ffitest_complex_checksum(c18_p.ptr, c18_p.len), c18_p.len)  # 1007.0 2

    print("== case: borrow_f32 ==")
    auto c1_a = array[f32]([1.5, 2.5, 4.0])
    with pin(c1_a) as c1_p:
        print(zap_ffitest_sum_f32(c1_p.ptr, c1_p.len), c1_p.len)  # 8.0 3

    print("== case: borrow_f64 ==")
    auto c2_a = array[f64]([1.0, 2.0, 3.0, 4.0, 5.0])
    with pin(c2_a) as c2_p:
        print(zap_ffitest_sum_f64(c2_p.ptr, c2_p.len), c2_p.len)  # 15.0 5

    print("== case: borrow_i16 ==")
    auto c3_a = array[i16]([100, 200, 300])
    with pin(c3_a) as c3_p:
        print(zap_ffitest_sum_i16(c3_p.ptr, c3_p.len), c3_p.len)  # 600 3

    print("== case: borrow_i32 ==")
    auto c4_a = array[i32]([10, 20, 30, 40])
    with pin(c4_a) as c4_p:
        print(zap_ffitest_sum_i32(c4_p.ptr, c4_p.len), c4_p.len)  # 100 4

    print("== case: borrow_i64 ==")
    auto c5_a = array[i64]([1, 2, 3, 4, 5, 6])
    with pin(c5_a) as c5_p:
        print(zap_ffitest_sum_i64(c5_p.ptr, c5_p.len), c5_p.len)  # 21 6

    print("== case: borrow_i8 ==")
    auto c6_a = array[i8]([1, 2, 3, -4])  # signed: C reads -4 correctly
    with pin(c6_a) as c6_p:
        print(zap_ffitest_sum_i8(c6_p.ptr, c6_p.len), c6_p.len)  # 2 4

    print("== case: borrow_u16 ==")
    auto c7_a = array[u16]([1000, 2000, 3000])
    with pin(c7_a) as c7_p:
        print(zap_ffitest_sum_u16(c7_p.ptr, c7_p.len), c7_p.len)  # 6000 3

    print("== case: borrow_u32 ==")
    auto c8_a = array[u32]([100000, 200000])
    with pin(c8_a) as c8_p:
        print(zap_ffitest_sum_u32(c8_p.ptr, c8_p.len), c8_p.len)  # 300000 2

    print("== case: borrow_u64 ==")
    auto c9_a = array[u64]([1, 2, 3])
    with pin(c9_a) as c9_p:
        print(zap_ffitest_sum_u64(c9_p.ptr, c9_p.len), c9_p.len)  # 6 3

    print("== case: borrow_u8 ==")
    auto c10_a = array[u8]([10, 20, 30, 40])
    with pin(c10_a) as c10_p:
        print(zap_ffitest_sum_u8(c10_p.ptr, c10_p.len), c10_p.len)  # 100 4

    print("== case: contiguous_window ==")
    auto c12_a = array[i64]([10, 20, 30, 40, 50, 60])
    auto c12_w = c12_a[2:5]  # [30, 40, 50] — unit-step window, still contiguous
    with pin(c12_w) as c12_p:
        print(zap_ffitest_sum_i64(c12_p.ptr, c12_p.len), c12_p.len)  # 120 3

    print("== case: empty ==")
    auto c13_a = array[i64]([1, 2, 3])
    auto c13_z = c13_a[1:1]  # empty contiguous view
    with pin(c13_z) as c13_p:
        print(zap_ffitest_sum_i64(c13_p.ptr, c13_p.len), c13_p.len)  # 0 0

    print("== case: len_count ==")
    auto c14_a = array[i64]([[1, 2, 3], [4, 5, 6]])  # shape (2, 3)
    with pin(c14_a) as c14_p:
        print(c14_p.len)  # 6 (total elements, not dims[0] == 2)

    print("== case: multidim_flat ==")
    auto c15_a = array[i32]([[1, 2], [3, 4]])  # row-major 1,2,3,4
    with pin(c15_a) as c15_p:
        print(zap_ffitest_sum_i32(c15_p.ptr, c15_p.len), c15_p.len)  # 10 4

    print("== case: strided_rejected ==")
    auto c16_a = array[i64]([10, 20, 30, 40, 50, 60])
    auto c16_sv = c16_a[::2]  # [10, 30, 50] — strided (non-contiguous)
    try:
        with pin(c16_sv) as c16_p:
            print(zap_ffitest_sum_i64(c16_p.ptr, c16_p.len))
        print("no raise")
    except ValueError:
        print("caught")

    print("== case: writeback ==")
    auto c17_a = array[f64]([1.0, 2.0, 3.0, 4.0])
    with pin(c17_a) as c17_p:
        auto c17_n = zap_ffitest_scal_f64(c17_p.ptr, c17_p.len, 2.0)  # x[i] *= 2
    print(c17_a[0], sum(c17_a))  # 2.0 20.0 — mutation visible after the region
