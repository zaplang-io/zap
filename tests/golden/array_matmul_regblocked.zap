# Correctness battery for the register-blocked f64 floor (#2105). Run with
# ZAP_ACCEL=native to force the own kernel. All shapes are >= the RB floor
# (64*64*64) so they exercise the register-blocked path, and cover MR/NR/block
# remainders. Values are exact (ones-products and integer arange sums), so the
# result is independent of FMA. Prints "FAIL 0" on success.
def main():
    auto fail = 0

    # ones(m,k) @ ones(k,n): every element == k, sum == m*n*k. Remainder battery.
    auto a = ones[f64]((64, 64)) @ ones[f64]((64, 64))  # all full 8x8 tiles
    if sum(a) != 262144.0:
        fail = fail + 1
    if a[0, 0] != 64.0:
        fail = fail + 1
    if a[63, 63] != 64.0:
        fail = fail + 1

    auto b = ones[f64]((70, 70)) @ ones[f64]((70, 70))  # 70%8=6: m,n,k tails
    if sum(b) != 343000.0:
        fail = fail + 1
    if b[69, 69] != 70.0:
        fail = fail + 1

    auto c = ones[f64]((65, 65)) @ ones[f64]((65, 65))  # 65%8=1: 1-row/col tail
    if sum(c) != 274625.0:
        fail = fail + 1
    if c[64, 64] != 65.0:
        fail = fail + 1

    auto d = ones[f64]((100, 80)) @ ones[f64]((80, 64))  # rectangular, m tail
    if sum(d) != 512000.0:
        fail = fail + 1
    if d[99, 63] != 80.0:
        fail = fail + 1

    auto e = ones[f64]((1, 512)) @ ones[f64]((512, 512))  # m==1: mr=1 edge tile
    if sum(e) != 262144.0:
        fail = fail + 1
    if e[0, 511] != 512.0:
        fail = fail + 1

    auto f = ones[f64]((512, 512)) @ ones[f64]((512, 1))  # n==1: nr=1 edge tile
    if sum(f) != 262144.0:
        fail = fail + 1
    if f[511, 0] != 512.0:
        fail = fail + 1

    auto g = ones[f64]((300, 1)) @ ones[f64]((1, 900))  # k==1: KCb=1
    if sum(g) != 270000.0:
        fail = fail + 1
    if g[299, 899] != 1.0:
        fail = fail + 1

    # Order-sensitive: arange(0,4096).reshape(64,64) @ ones(64,64). Output cell
    # (i,*) is the row sum of row i = sum_k (i*64 + k) = 4096*i + 2016 (exact).
    # Catches a transpose / index / panel-order bug the symmetric ones-product
    # cannot. Mixed i64 @ f64 also exercises the promote-to-double path.
    auto ar = arange[i64](0, 4096).reshape(64, 64) @ ones[f64]((64, 64))
    for i in range(64):
        auto rs = float(4096 * i + 2016)
        for j in range(64):
            if ar[i, j] != rs:
                fail = fail + 1

    print("FAIL", fail)
