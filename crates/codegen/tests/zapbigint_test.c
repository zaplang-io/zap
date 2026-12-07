/* zapbigint_test.c — standalone unit test for bigint conversions to and from
 * signed and unsigned 64-bit integers (#1882, #2283). The `ZapBigInt` core lives
 * in the monolithic `crates/codegen/src/zaprt.c` (not a runtime .inc.c
 * fragment), so the functions under test are reproduced VERBATIM below behind a
 * malloc-backed `zap_buf` and a longjmp `zap_panic_typed` stub, then exercised
 * numerically under ASan+UBSan with plain `cc` (no LLVM — runs on the laptop CI
 * that cannot build the Immix codegen). This is the host-side numeric gate; the
 * behavioural end-to-end gate is tests/golden/bigint_unsigned_conv.zap on the
 * LLVM-18 codegen matrix.
 *
 * KEEP IN SYNC with crates/codegen/src/zaprt.c: the `zap_big_*` /
 * `zap_bigint_*` bodies below are a faithful copy of the real runtime. If the
 * real functions change, update the copies here (they are tiny and
 * self-contained — only `zap_big_make`/`zap_big_trim` are shared deps).
 *
 *   cc crates/codegen/tests/zapbigint_test.c -o t && ./t
 */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>

/* --- runtime constants this slice relies on (match zaprt.c) ----------------- */
enum {
    ZAP_EXC_ARITHMETIC_ERROR = 8,
    ZAP_EXC_OVERFLOW_ERROR = 25
};

/* --- raise-catching stub for zap_panic_typed -------------------------------- */
static jmp_buf zb_jmp;
static int zb_in_try = 0;
static int64_t zb_code = -1;

void zap_panic_typed(int64_t type_id, void *message) {
    (void)message;
    zb_code = type_id;
    if (zb_in_try) {
        longjmp(zb_jmp, 1);
    }
    fprintf(stderr, "FATAL: uncaught zap_panic_typed(%lld)\n", (long long)type_id);
    abort();
}
/* The real `zap_str_new` publishes a GC `ZapStr`; the conversion functions only
 * pass the result to the panic machinery, so a no-op stub is faithful here. */
void *zap_str_new(const char *data, int64_t len) {
    (void)len;
    return (void *)data;
}
/* `zap_buf` is the GC bump-allocator; the bigint objects under test are
 * pointer-free leaves, so malloc is a faithful stand-in for a host unit test.
 * The harness deliberately never frees these GC-stub allocations (the real GC
 * owns object lifetime), so turn OFF LeakSanitizer — which ships with ASan on
 * Linux CI but not macOS, and would otherwise fail the run on the intentional
 * leaks. ASan's bounds/UB checks (the actual point of this harness) stay on. */
const char *__asan_default_options(void) {
    return "detect_leaks=0";
}
static void *zap_buf(int64_t n) {
    void *p = malloc((size_t)n);
    if (!p) abort();
    return p;
}

/* =========================================================================
 * VERBATIM copies from crates/codegen/src/zaprt.c (see KEEP IN SYNC note).
 * ========================================================================= */
typedef struct {
    int32_t sign;
    uint32_t n;
    uint32_t limb[];
} ZapBigInt;

static void zap_big_trim_unused(void) { /* raw_trim is only used via make */ }

static ZapBigInt *zap_big_make(int sign, const uint32_t *limbs, uint32_t n) {
    while (n && limbs[n - 1] == 0) n--;
    ZapBigInt *v = (ZapBigInt *)zap_buf((int64_t)(sizeof(ZapBigInt) + n * sizeof(uint32_t)));
    v->sign = n ? (sign < 0 ? -1 : 1) : 0;
    v->n = n;
    if (n) memcpy(v->limb, limbs, n * sizeof(uint32_t));
    return v;
}

void *zap_bigint_from_i64(int64_t x) {
    uint64_t mag = x < 0 ? (uint64_t)(-(x + 1)) + 1 : (uint64_t)x;
    uint32_t limbs[2] = {(uint32_t)mag, (uint32_t)(mag >> 32)};
    return zap_big_make(x < 0 ? -1 : 1, limbs, limbs[1] ? 2 : limbs[0] ? 1 : 0);
}
void *zap_bigint_from_u64(uint64_t x) {
    uint32_t limbs[2] = {(uint32_t)x, (uint32_t)(x >> 32)};
    return zap_big_make(1, limbs, limbs[1] ? 2 : limbs[0] ? 1 : 0);
}
int64_t zap_bigint_to_i64(void *p) {
    const ZapBigInt *a = (const ZapBigInt *)p;
    if (a->n > 2 || (a->n == 2 &&
        ((a->sign >= 0 && a->limb[1] > 0x7fffffffU) ||
         (a->sign < 0 && (a->limb[1] > 0x80000000U ||
          (a->limb[1] == 0x80000000U && a->limb[0] != 0)))))) {
        const char message[] = "bigint does not fit in int64";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR,
                        zap_str_new(message, sizeof message - 1));
    }
    uint64_t mag = a->n ? a->limb[0] : 0;
    if (a->n > 1) mag |= (uint64_t)a->limb[1] << 32;
    if (a->sign < 0) return mag == (1ULL << 63) ? INT64_MIN : -(int64_t)mag;
    return (int64_t)mag;
}
uint64_t zap_bigint_to_u64(void *p) {
    const ZapBigInt *a = (const ZapBigInt *)p;
    if (a->sign < 0) {
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR,
            zap_str_new("cannot convert negative bigint to uint64", 40));
    }
    if (a->n > 2) {
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR,
            zap_str_new("bigint does not fit in uint64", 29));
    }
    uint64_t mag = a->n ? a->limb[0] : 0;
    if (a->n > 1) mag |= (uint64_t)a->limb[1] << 32;
    return mag;
}
/* ===================== end verbatim copies ================================ */

/* --- assertion plumbing ----------------------------------------------------- */
static int zb_pass = 0, zb_fail = 0;

#define CHECK(cond, ...)                                                        \
    do {                                                                        \
        if (cond) {                                                             \
            zb_pass++;                                                          \
        } else {                                                                \
            zb_fail++;                                                          \
            fprintf(stderr, "FAIL %s:%d: ", __FILE__, __LINE__);                \
            fprintf(stderr, __VA_ARGS__);                                       \
            fprintf(stderr, "\n");                                              \
        }                                                                       \
    } while (0)

/* Assert from_u64(x) builds the expected limb layout + round-trips via to_u64. */
static void check_from_u64(uint64_t x, int exp_n, int exp_sign) {
    const ZapBigInt *b = (const ZapBigInt *)zap_bigint_from_u64(x);
    CHECK(b->sign == exp_sign, "from_u64(%llu): sign %d != %d",
          (unsigned long long)x, b->sign, exp_sign);
    CHECK((int)b->n == exp_n, "from_u64(%llu): n %u != %d",
          (unsigned long long)x, b->n, exp_n);
    if (exp_n >= 1)
        CHECK(b->limb[0] == (uint32_t)x, "from_u64(%llu): limb0 wrong",
              (unsigned long long)x);
    if (exp_n >= 2)
        CHECK(b->limb[1] == (uint32_t)(x >> 32), "from_u64(%llu): limb1 wrong",
              (unsigned long long)x);
    /* Round-trip: to_u64 recovers the exact unsigned value. */
    zb_in_try = 1;
    if (setjmp(zb_jmp) == 0) {
        uint64_t back = zap_bigint_to_u64((void *)b);
        zb_in_try = 0;
        CHECK(back == x, "round-trip from_u64->to_u64(%llu) = %llu",
              (unsigned long long)x, (unsigned long long)back);
    } else {
        zb_in_try = 0;
        CHECK(0, "round-trip from_u64->to_u64(%llu) unexpectedly raised %lld",
              (unsigned long long)x, (long long)zb_code);
    }
}

/* Assert to_u64 raises OverflowError for the given bigint. */
static void check_to_u64_raises(void *b, const char *what) {
    zb_code = -1;
    zb_in_try = 1;
    if (setjmp(zb_jmp) == 0) {
        uint64_t v = zap_bigint_to_u64(b);
        zb_in_try = 0;
        CHECK(0, "to_u64(%s) = %llu but expected OverflowError", what,
              (unsigned long long)v);
    } else {
        zb_in_try = 0;
        CHECK(zb_code == ZAP_EXC_OVERFLOW_ERROR,
              "to_u64(%s) raised %lld, expected OverflowError(%d)", what,
              (long long)zb_code, ZAP_EXC_OVERFLOW_ERROR);
    }
}

static void check_to_i64_raises(void *b, const char *what) {
    zb_code = -1;
    zb_in_try = 1;
    if (setjmp(zb_jmp) == 0) {
        int64_t value = zap_bigint_to_i64(b);
        zb_in_try = 0;
        CHECK(0, "to_i64(%s) = %lld but expected OverflowError",
              what, (long long)value);
    } else {
        zb_in_try = 0;
        CHECK(zb_code == ZAP_EXC_OVERFLOW_ERROR,
              "to_i64(%s) raised %lld, expected OverflowError(%d)",
              what, (long long)zb_code, ZAP_EXC_OVERFLOW_ERROR);
    }
}

int main(void) {
    (void)zap_big_trim_unused;

    /* from_u64 builds the TRUE magnitude across every boundary (the #2283 bug
     * reinterpreted uint64>INT64_MAX as a negative int64 via from_i64). */
    check_from_u64(0, 0, 0);                        /* canonical zero */
    check_from_u64(1, 1, 1);
    check_from_u64(255, 1, 1);                      /* uint8 max */
    check_from_u64(65535, 1, 1);                    /* uint16 max */
    check_from_u64(0xFFFFFFFFULL, 1, 1);            /* uint32 max (one limb) */
    check_from_u64(0x100000000ULL, 2, 1);           /* 2^32 (spills to 2 limbs) */
    check_from_u64(0x7FFFFFFFFFFFFFFFULL, 2, 1);    /* int64 max */
    check_from_u64(0x8000000000000000ULL, 2, 1);    /* int64 max + 1 */
    check_from_u64(0xFFFFFFFFFFFFFFFFULL, 2, 1);    /* uint64 max */
    check_from_u64(12345678901234567890ULL, 2, 1);  /* mid-range */

    /* Direct proof that from_u64 and the signed from_i64 DIVERGE for bits whose
     * signed reading is negative — the exact #2283 defect. */
    {
        const ZapBigInt *u = (const ZapBigInt *)zap_bigint_from_u64(0xFFFFFFFFFFFFFFFFULL);
        const ZapBigInt *s = (const ZapBigInt *)zap_bigint_from_i64((int64_t)0xFFFFFFFFFFFFFFFFULL);
        CHECK(u->sign == 1, "from_u64(uint64 max) must be positive");
        CHECK(s->sign == -1, "from_i64 of the same bits is -1 (the old wrong path)");
    }

    /* to_u64: a negative bigint is out of uint64 range -> OverflowError. */
    check_to_u64_raises(zap_bigint_from_i64(-1), "bigint(-1)");
    check_to_u64_raises(zap_bigint_from_i64(-5), "bigint(-5)");
    check_to_u64_raises(zap_bigint_from_i64(INT64_MIN), "bigint(INT64_MIN)");

    /* to_u64: a bigint >= 2^64 (3 limbs) is out of uint64 range -> Overflow. */
    {
        uint32_t limbs3[3] = {0, 0, 1};             /* 2^64 */
        ZapBigInt *big = zap_big_make(1, limbs3, 3);
        check_to_u64_raises((void *)big, "2^64");
        uint32_t limbs3b[3] = {0xFFFFFFFFu, 0xFFFFFFFFu, 0xFFFFFFFFu}; /* 2^96-1 */
        ZapBigInt *huge = zap_big_make(1, limbs3b, 3);
        check_to_u64_raises((void *)huge, "2^96-1");
    }

    /* to_u64 on the exact boundaries (built from strings' worth of values via
     * from_u64) recovers the value — covered by check_from_u64 round-trips, but
     * assert the headline repro values explicitly too. */
    {
        zb_in_try = 1;
        if (setjmp(zb_jmp) == 0) {
            uint64_t v = zap_bigint_to_u64(zap_bigint_from_u64(0xFFFFFFFFFFFFFFFFULL));
            zb_in_try = 0;
            CHECK(v == 0xFFFFFFFFFFFFFFFFULL, "to_u64(uint64 max) = %llu",
                  (unsigned long long)v);
        } else {
            zb_in_try = 0;
            CHECK(0, "to_u64(uint64 max) unexpectedly raised");
        }
    }

    /* Signed conversion preserves both inclusive boundaries and raises the
     * typed exception the time module catches for out-of-range arguments. */
    CHECK(zap_bigint_to_i64(zap_bigint_from_i64(INT64_MIN)) == INT64_MIN,
          "int64 minimum must round-trip");
    CHECK(zap_bigint_to_i64(zap_bigint_from_i64(INT64_MAX)) == INT64_MAX,
          "int64 maximum must round-trip");
    CHECK(zap_bigint_to_i64(zap_bigint_from_i64(0)) == 0,
          "zero must round-trip");
    check_to_i64_raises(zap_bigint_from_u64((uint64_t)INT64_MAX + 1), "2^63");
    const uint32_t below_min[] = {1, 0x80000000u};
    check_to_i64_raises(zap_big_make(-1, below_min, 2), "-2^63 - 1");
    const uint32_t wide[] = {0, 0, 1};
    check_to_i64_raises(zap_big_make(1, wide, 3), "2^64");
    check_to_i64_raises(zap_big_make(-1, wide, 3), "-2^64");

    printf("zapbigint_test: %d passed, %d failed\n", zb_pass, zb_fail);
    return zb_fail == 0 ? 0 : 1;
}
