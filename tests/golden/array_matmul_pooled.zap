# Pool-reuse battery for the register-blocked f64 floor (#2154). Run with
# ZAP_ACCEL=native to force the own kernel. The packing scratch is now a
# thread-local pool reused across `@` calls and grown on demand, so this drives
# many calls in one process to catch any cross-call corruption:
#   1. repeated same-shape calls (warm reuse — the case pooling optimizes);
#   2. a large call (grows the pool to many bands) then a smaller call (reuses
#      the now-larger pool — stale tail data must never leak into the result);
#   3. an alternating size sequence (grow / reuse / grow).
# All shapes are >= the RB floor (64*64*64). Values are exact (ones-products and
# an order-sensitive arange sum), independent of FMA. Prints "FAIL 0" on success.
def main():
    auto fail = 0

    # (1) Warm reuse: the same 96x96 @ 96x96 == 96 in every cell, run 8 times.
    # After the first call the pool is sized and every later call reallocs zero
    # times; all 8 must agree.
    for _ in range(8):
        auto r = ones[f64]((96, 96)) @ ones[f64]((96, 96))
        if sum(r) != 884736.0:
            fail = fail + 1
        if r[95, 95] != 96.0:
            fail = fail + 1

    # (2) Grow then shrink: a big 512x512x512 (many bands) grows the pool, then a
    # small 64x64x64 reuses it. The small result must be exactly 64 everywhere —
    # if a stale 512-era tail leaked through packing it would not be.
    auto big = ones[f64]((512, 512)) @ ones[f64]((512, 512))
    if big[0, 0] != 512.0 or big[511, 511] != 512.0:
        fail = fail + 1
    auto small = ones[f64]((64, 64)) @ ones[f64]((64, 64))
    if sum(small) != 262144.0:
        fail = fail + 1
    if small[0, 0] != 64.0 or small[63, 63] != 64.0:
        fail = fail + 1

    # (3) Alternating sizes: 128 (grow) -> 80 (reuse) -> 256 (grow) -> 72 (reuse).
    auto a0 = ones[f64]((128, 128)) @ ones[f64]((128, 128))
    if a0[127, 0] != 128.0:
        fail = fail + 1
    auto a1 = ones[f64]((80, 80)) @ ones[f64]((80, 80))
    if a1[79, 79] != 80.0:
        fail = fail + 1
    auto a2 = ones[f64]((256, 256)) @ ones[f64]((256, 256))
    if a2[255, 255] != 256.0:
        fail = fail + 1
    auto a3 = ones[f64]((72, 72)) @ ones[f64]((72, 72))
    if a3[71, 71] != 72.0:
        fail = fail + 1

    # (4) Order-sensitive, run after the big calls so it reuses a grown pool:
    # arange(0,16384).reshape(128,128) @ ones(128,128). Output cell (i,*) is the
    # row sum of row i = sum_k (i*128 + k) = 16384*i + 8128 (exact). Catches a
    # transpose / panel-order / stale-data bug a symmetric ones-product cannot.
    auto ar = arange[i64](0, 16384).reshape(128, 128) @ ones[f64]((128, 128))
    for i in range(128):
        auto rs = float(16384 * i + 8128)
        for j in range(128):
            if ar[i, j] != rs:
                fail = fail + 1

    print("FAIL", fail)
