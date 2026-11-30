# Golden fixture: dtype-aware element-wise SIMD width. The vector body fills a
# 256-bit register per the widest operand (i8 -> 32 lanes, i16 -> 16, i32/f32 ->
# 8, i64/f64 -> 4) instead of a fixed 4 lanes. Every size below crosses its
# dtype's new vector width and leaves a scalar remainder, and arange makes each
# lane distinct so a lane-ordering or tail bug cannot hide behind a constant
# fill. Results are identical to the scalar reference (widening lanes must not
# change any value).
def main():
    # --- flat equal-shape add: result[k] = k + 1, checked inside the first
    #     vector block, at the block boundary, and into the scalar tail. ---
    auto a8 = arange[i8](0, 70) + full[i8](70, 1)  # vw=32: 32 + 32 + 6 tail
    print("i8", a8[0], a8[31], a8[32], a8[63], a8[64], a8[69])  # 1 32 33 64 65 70
    auto a16 = arange[i16](0, 38) + full[i16](38, 1)  # vw=16: 16 + 16 + 6
    print("i16", a16[0], a16[15], a16[16], a16[37])  # 1 16 17 38
    auto a32 = arange[i32](0, 22) + full[i32](22, 1)  # vw=8: 8 + 8 + 6
    print("i32", a32[0], a32[7], a32[8], a32[21])  # 1 8 9 22
    auto f32v = arange[f32](0.0, 22.0) + full[f32](22, 1.0)
    print("f32", f32v[0], f32v[7], f32v[8], f32v[21])  # 1.0 8.0 9.0 22.0
    auto a64 = arange[i64](0, 14) + full[i64](14, 1)  # vw=4: unchanged width
    print("i64", a64[0], a64[3], a64[4], a64[13])  # 1 4 5 14
    auto f64v = arange[f64](0.0, 14.0) + full[f64](14, 1.0)
    print("f64", f64v[0], f64v[3], f64v[13])  # 1.0 4.0 14.0

    # --- scalar broadcast (splat path): result[k] = k + 100 (i32, vw=8 + tail) ---
    auto sb = arange[i32](0, 22) + 100
    print("scalar", sb[0], sb[7], sb[8], sb[21])  # 100 107 108 121

    # --- 2-D broadcast (bcast inner-axis vector body at vw=8 + 6-tail):
    #     m[i, j] = 22*i + j, v[j] = j, so (m + v)[i, j] = 22*i + 2*j. ---
    auto m = arange[i32](0, 66).reshape(3, 22)
    auto v = arange[i32](0, 22)
    auto r = m + v
    print("bcast", r[0, 0], r[0, 21], r[2, 0], r[2, 21])  # 0 42 44 86
