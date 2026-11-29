# Golden fixture: the own blocked+SIMD floor-kernel zero-copy fast path (#1739,
# sibling of the #1735 BLAS change). With ZAP_ACCEL=native (set by the .env
# sidecar) every float `@` takes the own floor kernel regardless of size, and all
# integer `@` always does, so this exercises zap_matmul_{f,i}:
#   - a contiguous operand already of the accumulator dtype (f64 -> double acc,
#     i64 -> int64 acc) is read from its backing pointer with no copy;
#   - a contiguous *view* with a non-zero offset (a row of a larger matrix) must
#     still be read from data+off;
#   - a non-accumulator-dtype operand (i32) still goes through the
#     promote-and-copy path;
#   - the product is accumulated straight into the fresh result buffer (i64/f64
#     out), with no element-by-element copy-back.
# Values are ones-products / exact integer sums, so the result is identical
# whichever kernel runs and independent of accumulation order.
def main():
    # f64 fast path: both operands already f64 + contiguous, accumulate into res.
    auto d = ones[f64]((64, 64)) @ ones[f64]((64, 64))  # all 64.0
    print("f64", str(d[0, 0]), str(sum(d)))  # 64.0 262144.0

    # i64 @ i64 exact fast path: both operands i64, result i64, all in place.
    auto bi = ones[i64]((32, 32)) @ ones[i64]((32, 32))  # all 32
    print("i64", str(bi[0, 0]), str(sum(bi)))  # 32 32768

    # Non-zero-offset operand: a contiguous row view (off != 0) must still read
    # from data+off on the direct (no-copy) path.
    auto big = arange[f64](0, 12).reshape(3, 4)  # rows [0..3],[4..7],[8..11]
    auto rv = big[1] @ ones[f64]((4, 2))  # (4+5+6+7)=22 into each of 2 cols
    print("offview", str(rv[0]), str(rv[1]))  # 22.0 22.0

    # Mixed dtype, float out: f64 @ i32 -> f64; the i32 operand copies+promotes,
    # the f64 operand is handed over directly, product written into res.
    auto mf = ones[f64]((8, 8)) @ ones[i32]((8, 8))  # all 8.0
    print("mixedf", str(mf[0, 0]), str(sum(mf)))  # 8.0 512.0

    # Mixed dtype, integer out: i64 @ i32 -> i64 (exact); the i32 operand
    # copies+promotes, the i64 operand and the i64 result stay zero-copy.
    auto mi = ones[i64]((8, 8)) @ ones[i32]((8, 8))  # all 8
    print("mixedi", str(mi[0, 0]), str(sum(mi)))  # 8 512
