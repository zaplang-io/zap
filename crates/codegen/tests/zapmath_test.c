/* zapmath_test.c — standalone unit test for the `math` runtime (epic #1769,
 * subs #1770-#1775). Compiles `runtime/math_random.inc.c` in isolation (plain
 * `cc`, no LLVM, so it runs on the laptop CI that cannot build the Immix
 * codegen) under ASan+UBSan, and exercises the numeric kernels and the
 * domain/range raising paths that the audit found wrong:
 *   - #1772 fsum (Shewchuk + half-even reduction + inf/overflow), dist (scaled
 *     Neumaier norm), sumprod (double-length), isclose (OR-of-three tolerances);
 *   - #1773 scalar domain/range errors raise ValueError / ArithmeticError, with
 *     quiet-NaN inputs propagating;
 *   - #1771 gcd(INT64_MIN, 0) overflow, the checked unsigned->signed narrowing;
 *   - #1775 ulp / fmax / fmin / isnormal / issubnormal / signbit / log(x, base)
 *     / nextafter(x, y, steps).
 * A `zap_panic_typed` stub records the exception id and longjmps, so a raise is
 * caught and its id asserted. Exits 0 on success, non-zero on any failure.
 *
 *   cc crates/codegen/tests/zapmath_test.c -lm -lpthread -o t && ./t
 */

/* The fragment's `random` section calls `getentropy` on Linux, which glibc
 * declares in <unistd.h> only under _DEFAULT_SOURCE / _GNU_SOURCE. Define it
 * before any system header (harmless on macOS, which uses `arc4random_buf`). */
#define _GNU_SOURCE
#include <unistd.h>

#include <math.h>
#include <pthread.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

/* --- the runtime constants / shapes the fragment relies on (match zaprt.c) --- */
enum {
    ZAP_EXC_VALUE_ERROR = 3,
    ZAP_EXC_INDEX_ERROR = 6,
    ZAP_EXC_ARITHMETIC_ERROR = 8,
    ZAP_EXC_ZERO_DIVISION_ERROR = 9,
    ZAP_EXC_RUNTIME_ERROR = 10
};

typedef struct {
    int64_t len;
    int64_t cap;
    int64_t *data;
    uint8_t elem_ptr;
} ZapList;

/* --- raise-catching stub for zap_panic_typed -------------------------------- */
static jmp_buf zm_jmp;
static int zm_in_try = 0;
static int64_t zm_code = -1;

void zap_panic_typed(int64_t type_id, void *message) {
    (void)message;
    zm_code = type_id;
    if (zm_in_try) {
        longjmp(zm_jmp, 1);
    }
    fprintf(stderr, "FATAL: uncaught zap_panic_typed(%lld)\n", (long long)type_id);
    abort();
}
void *zap_str_new(const char *data, int64_t len) {
    (void)len;
    return (void *)data;
}
static double zap_f64_from_bits(int64_t w) {
    union {
        int64_t i;
        double d;
    } u;
    u.i = w;
    return u.d;
}
static void zap_np_lock(pthread_mutex_t *mu) { (void)mu; }
static void zap_np_unlock(pthread_mutex_t *mu) { (void)mu; }

#include "../src/runtime/math_random.inc.c"

/* --- test harness ---------------------------------------------------------- */
static int zm_fail = 0;
static int zm_pass = 0;

#define FAILF(...)                                                                                 \
    do {                                                                                           \
        printf("FAIL (%s:%d): ", __FILE__, __LINE__);                                              \
        printf(__VA_ARGS__);                                                                       \
        printf("\n");                                                                              \
        zm_fail++;                                                                                 \
    } while (0)

static int64_t bits(double d) {
    union {
        int64_t i;
        double d;
    } u;
    u.d = d;
    return u.i;
}

/* Exact (bit-identical) equality; -0.0 and +0.0 differ, NaN never equals. */
#define EQ_BITS(expr, want)                                                                        \
    do {                                                                                           \
        double got_ = (expr);                                                                      \
        double want_ = (want);                                                                     \
        if (bits(got_) != bits(want_)) {                                                           \
            FAILF("%s = %.17g, want %.17g", #expr, got_, want_);                                   \
        } else {                                                                                   \
            zm_pass++;                                                                             \
        }                                                                                          \
    } while (0)

/* Approximate equality (relative), for irrational results. */
#define CLOSE(expr, want, tol)                                                                     \
    do {                                                                                           \
        double got_ = (expr);                                                                      \
        double want_ = (want);                                                                     \
        double d_ = fabs(got_ - want_);                                                            \
        double s_ = fabs(want_) > 1.0 ? fabs(want_) : 1.0;                                         \
        if (!(d_ <= (tol) * s_)) {                                                                 \
            FAILF("%s = %.17g, want ~%.17g", #expr, got_, want_);                                  \
        } else {                                                                                   \
            zm_pass++;                                                                             \
        }                                                                                          \
    } while (0)

#define IS_NAN(expr)                                                                               \
    do {                                                                                           \
        double got_ = (expr);                                                                      \
        if (!(got_ != got_)) {                                                                     \
            FAILF("%s = %.17g, want NaN", #expr, got_);                                            \
        } else {                                                                                   \
            zm_pass++;                                                                             \
        }                                                                                          \
    } while (0)

#define EQ_I(expr, want)                                                                           \
    do {                                                                                           \
        int64_t got_ = (expr);                                                                     \
        int64_t want_ = (want);                                                                    \
        if (got_ != want_) {                                                                       \
            FAILF("%s = %lld, want %lld", #expr, (long long)got_, (long long)want_);               \
        } else {                                                                                   \
            zm_pass++;                                                                             \
        }                                                                                          \
    } while (0)

/* Assert that evaluating `expr` raises `want_code`. */
#define RAISES(want_code, expr)                                                                    \
    do {                                                                                           \
        zm_in_try = 1;                                                                             \
        zm_code = -1;                                                                              \
        volatile double sink_ = 0.0;                                                               \
        if (setjmp(zm_jmp) == 0) {                                                                 \
            sink_ = (double)(expr);                                                                \
            (void)sink_;                                                                           \
            zm_in_try = 0;                                                                         \
            FAILF("%s did not raise (expected code %d)", #expr, (int)(want_code));                 \
        } else {                                                                                   \
            zm_in_try = 0;                                                                         \
            if (zm_code != (want_code)) {                                                          \
                FAILF("%s raised %d, expected %d", #expr, (int)zm_code, (int)(want_code));         \
            } else {                                                                               \
                zm_pass++;                                                                         \
            }                                                                                      \
        }                                                                                          \
    } while (0)

/* Build a float ZapList in `buf` from the C doubles in `v`. */
static ZapList LF(int64_t *buf, const double *v, int n) {
    for (int i = 0; i < n; i++) {
        buf[i] = bits(v[i]);
    }
    ZapList l;
    l.len = n;
    l.cap = n;
    l.data = buf;
    l.elem_ptr = 0;
    return l;
}
/* Build an int ZapList in `buf`. */
static ZapList LI(int64_t *buf, const int64_t *v, int n) {
    for (int i = 0; i < n; i++) {
        buf[i] = v[i];
    }
    ZapList l;
    l.len = n;
    l.cap = n;
    l.data = buf;
    l.elem_ptr = 0;
    return l;
}

static void test_fsum(void) {
    int64_t b[16];
    {
        double v[] = {1.0, INFINITY};
        ZapList l = LF(b, v, 2);
        EQ_BITS(zap_math_fsum(&l), INFINITY); /* a finite + inf is inf, not nan */
    }
    {
        double v[] = {9007199254740992.0, 1.0, 7.888609052210118e-31};
        ZapList l = LF(b, v, 3);
        EQ_BITS(zap_math_fsum(&l), 9007199254740994.0);
    }
    {
        double v[] = {1e16, 1.0, 1e-16};
        ZapList l = LF(b, v, 3);
        EQ_BITS(zap_math_fsum(&l), nextafter(1e16, INFINITY)); /* 1.0000000000000002e16 */
    }
    {
        double v[] = {0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1};
        ZapList l = LF(b, v, 10);
        EQ_BITS(zap_math_fsum(&l), 1.0); /* exactly 1.0 */
    }
    {
        double v[] = {0.0};
        ZapList l = LF(b, v, 1);
        EQ_BITS(zap_math_fsum(&l), 0.0);
        l.len = 0;
        EQ_BITS(zap_math_fsum(&l), 0.0); /* empty -> 0.0 */
    }
    {
        double v[] = {INFINITY, -INFINITY};
        ZapList l = LF(b, v, 2);
        RAISES(ZAP_EXC_VALUE_ERROR, zap_math_fsum(&l)); /* -inf + inf */
    }
    {
        double v[] = {1e308, 1e308};
        ZapList l = LF(b, v, 2);
        RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_fsum(&l)); /* intermediate overflow */
    }
}

static void test_dist(void) {
    int64_t b1[8], b2[8];
    {
        double p[] = {1e200}, q[] = {0.0};
        ZapList lp = LF(b1, p, 1), lq = LF(b2, q, 1);
        EQ_BITS(zap_math_dist(&lp, &lq), 1e200); /* no spurious overflow */
    }
    {
        double p[] = {1e-200}, q[] = {0.0};
        ZapList lp = LF(b1, p, 1), lq = LF(b2, q, 1);
        EQ_BITS(zap_math_dist(&lp, &lq), 1e-200); /* no spurious underflow */
    }
    {
        double p[] = {3.0, 4.0}, q[] = {0.0, 0.0};
        ZapList lp = LF(b1, p, 2), lq = LF(b2, q, 2);
        EQ_BITS(zap_math_dist(&lp, &lq), 5.0);
    }
    {
        double p[] = {INFINITY, NAN}, q[] = {0.0, 0.0};
        ZapList lp = LF(b1, p, 2), lq = LF(b2, q, 2);
        EQ_BITS(zap_math_dist(&lp, &lq), INFINITY); /* inf dominates the nan */
    }
    {
        double p[] = {NAN}, q[] = {0.0};
        ZapList lp = LF(b1, p, 1), lq = LF(b2, q, 1);
        IS_NAN(zap_math_dist(&lp, &lq));
    }
    {
        double p[] = {1.0, 2.0}, q[] = {1.0, 2.0, 3.0};
        ZapList lp = LF(b1, p, 2), lq = LF(b2, q, 3);
        RAISES(ZAP_EXC_VALUE_ERROR, zap_math_dist(&lp, &lq)); /* length mismatch */
    }
}

static void test_sumprod(void) {
    int64_t b1[16], b2[16];
    {
        double p[] = {0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1};
        double q[] = {1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0};
        ZapList lp = LF(b1, p, 10), lq = LF(b2, q, 10);
        EQ_BITS(zap_math_sumprod_f64(&lp, &lq), 1.0);
    }
    {
        double p[] = {1e100, 1.0, -1e100}, q[] = {1.0, 1.0, 1.0};
        ZapList lp = LF(b1, p, 3), lq = LF(b2, q, 3);
        EQ_BITS(zap_math_sumprod_f64(&lp, &lq), 1.0); /* catastrophic cancellation */
    }
    {
        double p[] = {2.0, 3.0}, q[] = {4.0, 5.0};
        ZapList lp = LF(b1, p, 2), lq = LF(b2, q, 2);
        EQ_BITS(zap_math_sumprod_f64(&lp, &lq), 23.0);
    }
    {
        int64_t p[] = {1, 2, 3}, q[] = {4, 5, 6};
        ZapList lp = LI(b1, p, 3), lq = LI(b2, q, 3);
        EQ_I(zap_math_sumprod_i64(&lp, &lq), 32); /* 4+10+18 */
    }
    {
        /* mixed int/float form: p int, q float. 1*0.5 + 2*0.5 + 3*0.5 == 3.0 */
        int64_t pi[] = {1, 2, 3};
        double qf[] = {0.5, 0.5, 0.5};
        ZapList lp = LI(b1, pi, 3), lq = LF(b2, qf, 3);
        EQ_BITS(zap_math_sumprod_f64x(&lp, 0, &lq, 1), 3.0);
    }
    {
        /* both-float via the x-form matches the plain f64 form. */
        double p[] = {1e100, 1.0, -1e100}, q[] = {1.0, 1.0, 1.0};
        ZapList lp = LF(b1, p, 3), lq = LF(b2, q, 3);
        EQ_BITS(zap_math_sumprod_f64x(&lp, 1, &lq, 1), 1.0);
    }
    {
        double p[] = {1.0}, q[] = {1.0, 2.0};
        ZapList lp = LF(b1, p, 1), lq = LF(b2, q, 2);
        RAISES(ZAP_EXC_VALUE_ERROR, zap_math_sumprod_f64(&lp, &lq));
    }
}

static void test_isclose(void) {
    /* NaN rel_tol must not hide a satisfiable abs_tol (the OR-of-three fix). */
    EQ_I(zap_math_isclose(1.0, 2.0, NAN, 10.0), 1);
    EQ_I(zap_math_isclose(1.0, 1.0, 1e-9, 0.0), 1); /* exact equality */
    EQ_I(zap_math_isclose(1.0, 1.1, 0.2, 0.0), 1);
    EQ_I(zap_math_isclose(1.0, 1.1, 0.05, 0.0), 0);
    EQ_I(zap_math_isclose(INFINITY, INFINITY, 1e-9, 0.0), 1);  /* +inf == +inf */
    EQ_I(zap_math_isclose(INFINITY, -INFINITY, 1e-9, 0.0), 0); /* lone inf */
    EQ_I(zap_math_isclose(NAN, NAN, 1e-9, 1.0), 0);            /* NaN operand */
    EQ_I(zap_math_isclose(1.0, 1.0000001, 0.0, 1e-3), 1);      /* abs_tol only */
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_isclose(1.0, 1.0, -1e-9, 0.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_isclose(1.0, 1.0, 1e-9, -1.0));
}

static void test_domain_range(void) {
    /* sqrt / log family. */
    EQ_BITS(zap_math_sqrt(4.0), 2.0);
    IS_NAN(zap_math_sqrt(NAN)); /* quiet NaN propagates, no raise */
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_sqrt(-1.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_log(0.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_log(-1.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_log2(0.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_log10(-1.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_log1p(-1.0));
    CLOSE(zap_math_log(exp(1.0)), 1.0, 1e-15);
    /* inverse trig / hyperbolic domain. */
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_asin(2.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_acos(2.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_acosh(0.5));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_atanh(1.0));
    /* trig at infinity. */
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_sin(INFINITY));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_cos(INFINITY));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_tan(INFINITY));
    IS_NAN(zap_math_sin(NAN));
    /* fmod / remainder. */
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_fmod(1.0, 0.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_fmod(INFINITY, 1.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_remainder(1.0, 0.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_remainder(INFINITY, 1.0));
    EQ_BITS(zap_math_fmod(5.0, 3.0), 2.0);
    /* math.pow (own raising wrapper). */
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_pow(0.0, -1.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_pow(-8.0, 1.0 / 3.0));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_pow(10.0, 400.0));
    EQ_BITS(zap_math_pow(2.0, 10.0), 1024.0);
    /* gamma / lgamma. */
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_gamma(0.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_gamma(-1.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_gamma(-INFINITY));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_lgamma(0.0));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_gamma(172.0));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_lgamma(1e308));
    CLOSE(zap_math_gamma(5.0), 24.0, 1e-13);
    EQ_BITS(zap_math_gamma(INFINITY), INFINITY); /* gamma(inf) = inf, no raise */
    /* fma. */
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_fma(INFINITY, 0.0, 1.0));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_fma(1e308, 10.0, 0.0));
    EQ_BITS(zap_math_fma(2.0, 3.0, 4.0), 10.0);
    /* range (overflow) errors. */
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_exp(1000.0));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_exp2(2000.0));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_expm1(1000.0));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_cosh(1000.0));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_sinh(1000.0));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_ldexp(1.0, 2000));
    EQ_BITS(zap_math_ldexp(0.5, 4), 8.0);
    /* log(x, base) (#1775). */
    CLOSE(zap_math_log_base(8.0, 2.0), 3.0, 1e-15);
    CLOSE(zap_math_log_base(1000.0, 10.0), 3.0, 1e-15);
    RAISES(ZAP_EXC_ZERO_DIVISION_ERROR, zap_math_log_base(8.0, 1.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_log_base(8.0, 0.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_log_base(-1.0, 2.0));
    /* nextafter(x, y, steps) (#1775). */
    EQ_BITS(zap_math_nextafter_steps(1.0, 2.0, 0), 1.0);
    EQ_BITS(zap_math_nextafter_steps(1.0, 2.0, 1), nextafter(1.0, 2.0));
    EQ_BITS(zap_math_nextafter_steps(1.0, 2.0, 2), nextafter(nextafter(1.0, 2.0), 2.0));
    RAISES(ZAP_EXC_VALUE_ERROR, zap_math_nextafter_steps(1.0, 2.0, -1));
}

static void test_integer_math(void) {
    EQ_I(zap_math_gcd(12, 8), 4);
    EQ_I(zap_math_gcd(0, 0), 0);
    EQ_I(zap_math_gcd(-12, 8), 4); /* always non-negative */
    EQ_I(zap_math_gcd(17, 5), 1);
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_gcd(INT64_MIN, 0)); /* 2**63 overflow */
    /* checked unsigned->signed narrowing. */
    EQ_I(zap_math_checked_u64_as_i64(5), 5);
    EQ_I(zap_math_checked_u64_as_i64((uint64_t)INT64_MAX), INT64_MAX);
    RAISES(ZAP_EXC_ARITHMETIC_ERROR, zap_math_checked_u64_as_i64(UINT64_MAX));
    RAISES(ZAP_EXC_ARITHMETIC_ERROR,
           zap_math_checked_u64_as_i64((uint64_t)INT64_MAX + 1ULL));
}

static void test_new_classify(void) {
    EQ_BITS(zap_math_ulp(1.0), 2.220446049250313e-16); /* 2^-52 */
    EQ_BITS(zap_math_ulp(0.0), nextafter(0.0, 1.0));    /* smallest subnormal */
    EQ_BITS(zap_math_ulp(INFINITY), INFINITY);
    IS_NAN(zap_math_ulp(NAN));
    EQ_BITS(zap_math_fmax(1.0, 2.0), 2.0);
    EQ_BITS(zap_math_fmax(1.0, NAN), 1.0); /* ignore a single NaN */
    EQ_BITS(zap_math_fmax(NAN, 2.0), 2.0);
    EQ_BITS(zap_math_fmin(1.0, 2.0), 1.0);
    EQ_BITS(zap_math_fmin(NAN, 2.0), 2.0);
    EQ_I(zap_math_isnormal(1.0), 1);
    EQ_I(zap_math_isnormal(0.0), 0);
    EQ_I(zap_math_isnormal(nextafter(0.0, 1.0)), 0); /* subnormal is not normal */
    EQ_I(zap_math_issubnormal(nextafter(0.0, 1.0)), 1);
    EQ_I(zap_math_issubnormal(1.0), 0);
    EQ_I(zap_math_issubnormal(0.0), 0);
    EQ_I(zap_math_signbit(-0.0), 1);
    EQ_I(zap_math_signbit(0.0), 0);
    EQ_I(zap_math_signbit(-3.0), 1);
}

static void test_randint_bounds(void) {
    zap_random_seed(42);
    EQ_I(zap_random_randint(INT64_MIN, INT64_MIN), INT64_MIN);
    EQ_I(zap_random_randint(INT64_MAX, INT64_MAX), INT64_MAX);
    for (int i = 0; i < 100; i++) {
        int64_t x = zap_random_randint(INT64_MIN, INT64_MAX - 1);
        int64_t y = zap_random_randint(-1, INT64_MAX);
        EQ_I(x < INT64_MAX, 1);
        EQ_I(y >= -1, 1);
    }
    zap_random_seed(42);
    EQ_I(zap_random_randint(INT64_MIN, INT64_MAX), -7676373272452217066LL);
}

int main(void) {
    test_fsum();
    test_dist();
    test_sumprod();
    test_isclose();
    test_domain_range();
    test_integer_math();
    test_new_classify();
    test_randint_bounds();
    printf("zapmath_test: %d passed, %d failed\n", zm_pass, zm_fail);
    return zm_fail == 0 ? 0 : 1;
}
