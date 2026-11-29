# Golden fixture: the threaded own blocked+SIMD floor kernel (#2004). The `.env`
# sidecar pins MAXPROCS=4 (so zap_matmul_{f,i} size a 4-worker pool) and
# ZAP_ACCEL=native (so EVERY float `@` takes the own floor regardless of size;
# integer `@` always does). The kernel parallelizes the output-row (`i`) loop
# only, over disjoint bands, so the per-cell `k`-accumulation order is unchanged
# and results are BIT-IDENTICAL (float) / EXACT (integer) to the serial kernel.
# Every value here is a ones-product or an exact integer sum, so the result is
# independent of how many bands run and of accumulation order — the same whether
# a cell is computed serially or on a worker thread.
#
# Above the thread floor (m*n*kk >= ZAP_MATMUL_THREAD_FLOOR, 64*64*64) the work is
# split across bands; below it the kernel stays serial (thread spawn/join would
# regress a tiny product). Both regimes are exercised in one run.
def main():
    # Above floor, square, threaded (m=64 -> 4 bands of 16 rows).
    auto d = ones[f64]((64, 64)) @ ones[f64]((64, 64))  # all 64.0
    print("f64sq", str(d[0, 0]), str(sum(d)))  # 64.0 262144.0

    # Above floor, square, integer (the main beneficiary — never goes to BLAS).
    auto bi = ones[i64]((64, 64)) @ ones[i64]((64, 64))  # all 64
    print("i64sq", str(bi[0, 0]), str(sum(bi)))  # 64 262144

    # Above floor, non-square (m=128 -> 4 bands of 32; n != m, kk != n).
    auto ns = ones[f64]((128, 32)) @ ones[f64]((32, 80))  # all 32.0
    print("nonsq", str(ns[0, 0]), str(sum(ns)))  # 32.0 327680.0

    # Above floor but m (3) < worker count (4): nthreads clamps to m, one row per
    # band, no empty bands.
    auto fr = ones[i64]((3, 400)) @ ones[i64]((400, 256))  # all 400
    print("fewrows", str(fr[0, 0]), str(sum(fr)))  # 400 307200

    # Above floor, mixed dtype: the i32 operand promotes through the copy path on
    # the calling thread before the bands spawn; f64 out is accumulated in place.
    auto mx = ones[f64]((64, 64)) @ ones[i32]((64, 64))  # all 64.0
    print("mixed", str(mx[0, 0]), str(sum(mx)))  # 64.0 262144.0

    # Just below the floor (63*63*63 = 250047 < 262144): serial, same results.
    auto bl = ones[i64]((63, 63)) @ ones[i64]((63, 63))  # all 63
    print("below", str(bl[0, 0]), str(sum(bl)))  # 63 250047

    # Vector form n=1 ((m,k) @ (k,) -> (m,)): below floor, serial.
    auto v1 = ones[f64]((5, 4)) @ ones[f64](4)  # each row sum = 4.0
    print("vecn", str(v1[0]), str(sum(v1)))  # 4.0 20.0

    # m=1 non-zero-offset row view ((1,k) @ (k,n) -> (n,)): a contiguous row of a
    # larger matrix (off != 0) read straight from data+off; m=1 so serial.
    auto big = arange[f64](0, 12).reshape(3, 4)  # rows [0..3],[4..7],[8..11]
    auto ov = big[1] @ ones[f64]((4, 2))  # (4+5+6+7)=22 into each of 2 cols
    print("offview", str(ov[0]), str(ov[1]))  # 22.0 22.0
