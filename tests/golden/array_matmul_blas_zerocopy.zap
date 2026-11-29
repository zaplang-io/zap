# Golden fixture: the BLAS gemm zero-copy fast path (#1735). With ZAP_ACCEL=fast
# (set by the .env sidecar) every float `@` takes the BLAS hand-off when a
# provider is linked, so this exercises zap_matmul_blas_{f64,f32}:
#   - contiguous f64/f32 operands are handed to gemm with no copy;
#   - a contiguous *view* with a non-zero offset (a row of a larger matrix) must
#     still be read from data+off;
#   - a non-gemm-dtype operand (i32) still goes through the promote-and-copy path;
#   - the result is written straight into the fresh result buffer.
# Values are ones-products / exact integer sums, so the result is identical
# whichever kernel runs (and whether or not a provider is linked -> `fast`
# degrades to the own floor, same numbers).
def main():
    # f64 fast path, both operands already f64 + contiguous, above the floor.
    auto d = ones[f64]((64, 64)) @ ones[f64]((64, 64))  # all 64.0
    print("f64", str(d[0, 0]), str(sum(d)))  # 64.0 262144.0

    # f32 fast path -> sgemm.
    auto s = ones[f32]((8, 16)) @ ones[f32]((16, 8))  # all 16.0
    print("f32", str(s[0, 0]), str(sum(s)))  # 16.0 1024.0

    # Non-zero-offset operand: a row view (contiguous, off != 0) must still gemm.
    auto big = arange[f64](0, 12).reshape(3, 4)  # rows [0..3],[4..7],[8..11]
    auto rv = big[1] @ ones[f64]((4, 2))  # (4+5+6+7)=22 into each of 2 cols
    print("offview", str(rv[0]), str(rv[1]))  # 22.0 22.0

    # Mixed dtype: f64 @ i32 -> out f64; the i32 operand still copies+promotes.
    auto mix = ones[f64]((8, 8)) @ ones[i32]((8, 8))  # all 8.0
    print("mixed", str(mix[0, 0]), str(sum(mix)))  # 8.0 512.0
