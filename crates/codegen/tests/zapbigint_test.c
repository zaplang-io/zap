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

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>

/* --- runtime constants this slice relies on (match zaprt.c) ----------------- */
enum {
    ZAP_EXC_VALUE_ERROR = 3,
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
/* bigint -> float64, rounded once to nearest with ties to even (#2503), like
 * CPython's float(int). The top 64 significant bits are converted by the C
 * u64 -> double conversion; any nonzero bit below them is folded into the
 * lowest kept bit as a sticky bit, which preserves the rounding decision
 * because 64 bits leave 11 bits below the binary64 guard bit. A magnitude
 * that rounds to 2**1024 or beyond raises OverflowError. */
double zap_bigint_to_f64(void *p) {
    const ZapBigInt *a = (const ZapBigInt *)p;
    if (a->n == 0) return 0.0;
    uint32_t top = a->limb[a->n - 1];
    int top_bits = 0;
    while (top_bits < 32 && (top >> top_bits) != 0) top_bits++;
    int64_t bits = (int64_t)(a->n - 1) * 32 + top_bits;
    uint64_t mantissa = 0;
    int64_t shift = bits > 64 ? bits - 64 : 0;
    for (int64_t b = 63; b >= 0; b--) {
        int64_t pos = shift + b;
        if (pos >= bits) continue;
        uint64_t bit = (a->limb[pos / 32] >> (pos % 32)) & 1u;
        mantissa |= bit << b;
    }
    if (shift > 0) {
        int sticky = 0;
        int64_t whole = shift / 32;
        for (int64_t i = 0; i < whole && !sticky; i++) sticky = a->limb[i] != 0;
        if (!sticky && shift % 32) {
            sticky = (a->limb[whole] & ((1u << (shift % 32)) - 1u)) != 0;
        }
        mantissa |= (uint64_t)sticky;
    }
    double x = (double)mantissa;
    if (shift > 0) {
        if (shift > 2000) {
            x = HUGE_VAL;
        } else {
            x = ldexp(x, (int)shift);
        }
    }
    if (isinf(x)) {
        const char message[] = "int too large to convert to float";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR,
                        zap_str_new(message, sizeof message - 1));
    }
    return a->sign < 0 ? -x : x;
}
static ZapBigInt *zap_big_parse_chars(const char *s, int64_t len) {
    int sign = 1;
    int64_t i = 0;
    if (i < len && (s[i] == '-' || s[i] == '+')) {
        if (s[i++] == '-') sign = -1;
    }
    unsigned radix = 10;
    if (i + 1 < len && s[i] == '0') {
        if (s[i + 1] == 'x' || s[i + 1] == 'X') radix = 16;
        else if (s[i + 1] == 'o' || s[i + 1] == 'O') radix = 8;
        else if (s[i + 1] == 'b' || s[i + 1] == 'B') radix = 2;
        if (radix != 10) i += 2;
    }
    uint32_t cap = (uint32_t)(len * 2 / 8 + 2);
    uint32_t *limbs = (uint32_t *)calloc(cap, sizeof(uint32_t));
    if (!limbs) abort();
    uint32_t n = 0;
    int saw_digit = 0;
    for (; i < len; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == '_') continue;
        unsigned d = c >= '0' && c <= '9' ? c - '0'
                   : c >= 'a' && c <= 'f' ? c - 'a' + 10
                   : c >= 'A' && c <= 'F' ? c - 'A' + 10 : radix;
        if (d >= radix) {
            free(limbs);
            /* `bigint(str)` on a malformed string raises a catchable ValueError
             * (#1657), like `int(str)`. The literal path is lexer-validated, so it
             * never reaches here. */
            zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                            zap_str_new("invalid literal for bigint", 26));
            return NULL;
        }
        saw_digit = 1;
        uint64_t carry = d;
        for (uint32_t j = 0; j < n; j++) {
            uint64_t x = (uint64_t)limbs[j] * radix + carry;
            limbs[j] = (uint32_t)x;
            carry = x >> 32;
        }
        if (carry && n < cap) limbs[n++] = (uint32_t)carry;
    }
    if (!saw_digit) {
        free(limbs);
        const char message[] = "invalid literal for bigint";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(message, sizeof message - 1));
        return NULL;
    }
    ZapBigInt *v = zap_big_make(sign, limbs, n);
    free(limbs);
    return v;
}
typedef struct {
    uint32_t n;
    uint32_t *limb;
} ZapBigRaw;

static void zap_big_trim(ZapBigRaw *a) {
    while (a->n && a->limb[a->n - 1] == 0) a->n--;
}
static int zap_big_cmp_abs(const ZapBigInt *a, const ZapBigInt *b) {
    if (a->n != b->n) return a->n < b->n ? -1 : 1;
    for (uint32_t i = a->n; i; i--) {
        if (a->limb[i - 1] != b->limb[i - 1])
            return a->limb[i - 1] < b->limb[i - 1] ? -1 : 1;
    }
    return 0;
}
static ZapBigRaw zap_big_raw_copy(const ZapBigInt *a) {
    ZapBigRaw r = {a->n, NULL};
    if (r.n) {
        r.limb = (uint32_t *)calloc(r.n, sizeof(uint32_t));
        if (!r.limb) abort();
        memcpy(r.limb, a->limb, r.n * sizeof(uint32_t));
    }
    return r;
}
static ZapBigRaw zap_big_raw_mul(const uint32_t *a, uint32_t an,
                                const uint32_t *b, uint32_t bn) {
    ZapBigRaw r = {an + bn, NULL};
    r.limb = (uint32_t *)calloc(r.n ? r.n : 1, sizeof(uint32_t));
    if (!r.limb) abort();
    for (uint32_t i = 0; i < an; i++) {
        uint64_t carry = 0;
        for (uint32_t j = 0; j < bn; j++) {
            uint64_t x = (uint64_t)a[i] * b[j] + r.limb[i + j] + carry;
            r.limb[i + j] = (uint32_t)x;
            carry = x >> 32;
        }
        uint32_t k = i + bn;
        while (carry && k < r.n) {
            uint64_t x = (uint64_t)r.limb[k] + carry;
            r.limb[k++] = (uint32_t)x;
            carry = x >> 32;
        }
    }
    zap_big_trim(&r);
    return r;
}

static void zap_panic(void *message) {
    zap_panic_typed(ZAP_EXC_ARITHMETIC_ERROR, message);
}

void *zap_bigint_pow(void *bp, void *ep) {
    const ZapBigInt *b = bp;
    const ZapBigInt *e = ep;
    int negative = b->sign < 0 && e->n && (e->limb[0] & 1);
    if (e->sign < 0) {
        if (!b->sign) {
            zap_panic(zap_str_new("zero cannot be raised to a negative power", 41));
            return NULL;
        }
        if (b->n == 1 && b->limb[0] == 1) return zap_bigint_from_i64(negative ? -1 : 1);
        return zap_bigint_from_i64(negative ? -1 : 0);
    }
    if (!e->sign) return zap_bigint_from_i64(1);
    if (!b->sign || (b->n == 1 && b->limb[0] == 1)) {
        return zap_bigint_from_i64(negative ? -1 : b->sign != 0);
    }
    ZapBigRaw acc = {1, calloc(1, sizeof(uint32_t))};
    ZapBigRaw base = zap_big_raw_copy(b);
    if (!acc.limb) abort();
    acc.limb[0] = 1;
    for (uint32_t i = 0; i < e->n; i++) {
        uint32_t bits = e->limb[i];
        for (uint32_t bit = 0; bit < 32; bit++) {
            if (bits & 1) {
                ZapBigRaw product = zap_big_raw_mul(acc.limb, acc.n, base.limb, base.n);
                free(acc.limb);
                acc = product;
            }
            bits >>= 1;
            if (i + 1 == e->n && !bits) break;
            ZapBigRaw squared = zap_big_raw_mul(base.limb, base.n, base.limb, base.n);
            free(base.limb);
            base = squared;
        }
    }
    ZapBigInt *v = zap_big_make(negative ? -1 : 1, acc.limb, acc.n);
    free(acc.limb);
    free(base.limb);
    return v;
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

static void check_parse_raises(const char *s) {
    zb_code = -1;
    zb_in_try = 1;
    if (setjmp(zb_jmp) == 0) {
        zap_big_parse_chars(s, (int64_t)strlen(s));
        zb_in_try = 0;
        CHECK(0, "bigint(%s) should raise ValueError", s);
    } else {
        zb_in_try = 0;
        CHECK(zb_code == ZAP_EXC_VALUE_ERROR, "bigint(%s) raised %lld",
              s, (long long)zb_code);
    }
}

/* float64(bigint) rounds once, to nearest with ties to even (#2503). The
 * expected values are CPython's float(int), written as hex floats. */
static const char *const zb_f64_cases[][2] = {
    {"0x0", "0x0.0p+0"},
    {"0x1", "0x1.0000000000000p+0"},
    {"-0x1", "-0x1.0000000000000p+0"},
    {"0x20000000000000", "0x1.0000000000000p+53"},
    {"0x20000000000001", "0x1.0000000000000p+53"},
    {"0x20000000000003", "0x1.0000000000002p+53"},
    {"-0x20000000000001", "-0x1.0000000000000p+53"},
    {"0x7fffffffffffffff", "0x1.0000000000000p+63"},
    {"0xffffffffffffffff", "0x1.0000000000000p+64"},
    {"0x10000000000000000", "0x1.0000000000000p+64"},
    {"0x10000000000000800", "0x1.0000000000000p+64"},
    {"0x10000000000000801", "0x1.0000000000001p+64"},
    {"0x800000000000040000000001", "0x1.0000000000001p+95"},
    {"-0x800000000000040000000001", "-0x1.0000000000001p+95"},
    {"0x800000000000040000000000", "0x1.0000000000000p+95"},
    {"0x8000000000000c0000000000", "0x1.0000000000002p+95"},
    {"0x1fffffffffffff80000000000000000000000000000000000000000000000000", "0x1.0000000000000p+253"},
    {"0x1fffffffffffff80000000000000000000000000000000000000000000000001", "0x1.0000000000000p+253"},
    {"0x100000000000000000000000000000000000000000000000001", "0x1.0000000000000p+200"},
    {"0x17e43c8800759ba59c08e14c7cd7aad86a4a458109f91c21c571dbe84d52d936f44abe8a3d5b48c100959d9d0b6cc856b3adc93b67aea8f8e067d2c8d04bc177f7b4287a6e3fcda36fa3b3342eaeb442e15d450952f4dd1000000000000000000000000000000000000000000000000000000000000000000000000000", "0x1.7e43c8800759cp+996"},
    {"-0x17e43c8800759ba59c08e14c7cd7aad86a4a458109f91c21c571dbe84d52d936f44abe8a3d5b48c100959d9d0b6cc856b3adc93b67aea8f8e067d2c8d04bc177f7b4287a6e3fcda36fa3b3342eaeb442e15d450952f4dd1000000000000000000000000000000000000000000000000000000000000000000000000000", "-0x1.7e43c8800759cp+996"},
    {"0x1655d2ce0563f7604e438536ea8bd18717a8d41ba44b36007fc71bfeedf8ddaa6168bcc52f6106c8206c1293f75602875a28bd71067dec768f857b788769fe7d07580e5e29afcfd919fb9a70357d9830e106a8c5a03ca5239747c67cf0f71db37d9dd11", "0x1.655d2ce0563f7p+792"},
    {"0x8000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000", "0x1.0000000000000p+1023"},
    {"0xfffffffffffffbffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "0x1.fffffffffffffp+1023"},
    {"0xfffffffffffff800000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000", "0x1.fffffffffffffp+1023"},
};
static const char *const zb_f64_overflow[] = {
    "0x10000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
    "0xfffffffffffffc00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
    "-0xfffffffffffffc00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
    "0x1b4ec7f91973ff3cb1ccf26fbc177c38db6e54582de258ff5190b8bc150afadb38030e5d0b7bf50120e5c0e6ad18e629853ce9946a0b2eccf6cfde0af8634bf8dc5a427fe4236ce5959baa0e776cdb47c4813e1e0c75ca271e1d059e08e4996aa4193a48ad3a24633ebdb32e9f0b824377e2fa9c10000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
};

static void check_to_f64(void) {
    for (size_t i = 0; i < sizeof zb_f64_cases / sizeof *zb_f64_cases; i++) {
        const char *text = zb_f64_cases[i][0];
        void *value = zap_big_parse_chars(text, (int64_t)strlen(text));
        double expected = strtod(zb_f64_cases[i][1], NULL);
        zb_in_try = 1;
        if (setjmp(zb_jmp) == 0) {
            double got = zap_bigint_to_f64(value);
            zb_in_try = 0;
            CHECK(got == expected, "to_f64(%s) = %a, expected %a", text, got, expected);
        } else {
            zb_in_try = 0;
            CHECK(0, "to_f64(%s) unexpectedly raised %lld", text, (long long)zb_code);
        }
    }
    for (size_t i = 0; i < sizeof zb_f64_overflow / sizeof *zb_f64_overflow; i++) {
        const char *text = zb_f64_overflow[i];
        void *value = zap_big_parse_chars(text, (int64_t)strlen(text));
        zb_code = -1;
        zb_in_try = 1;
        if (setjmp(zb_jmp) == 0) {
            double got = zap_bigint_to_f64(value);
            zb_in_try = 0;
            CHECK(0, "to_f64(%.20s...) = %a but expected OverflowError", text, got);
        } else {
            zb_in_try = 0;
            CHECK(zb_code == ZAP_EXC_OVERFLOW_ERROR, "to_f64 overflow raised %lld",
                  (long long)zb_code);
        }
    }
}

int main(void) {
    CHECK(zap_bigint_to_i64(zap_bigint_pow(zap_bigint_from_i64(10), zap_bigint_from_i64(1))) == 10,
          "a one-bit exponent should not square its base past the result");
    CHECK(zap_bigint_to_i64(zap_bigint_pow(zap_bigint_from_i64(-3), zap_bigint_from_i64(5))) == -243,
          "negative base and odd exponent");
    CHECK(zap_bigint_to_i64(zap_bigint_pow(zap_bigint_from_i64(-3), zap_bigint_from_i64(4))) == 81,
          "negative base and even exponent");
    const ZapBigInt *power = zap_bigint_pow(zap_bigint_from_i64(2), zap_bigint_from_i64(100));
    CHECK(power->n == 4 && power->limb[3] == 16 && power->limb[2] == 0 &&
              power->limb[1] == 0 && power->limb[0] == 0,
          "2^100 must have exactly bit 100 set");
    const uint32_t multilimbs[] = {1, 0, 1};
    CHECK(zap_bigint_to_i64(zap_bigint_pow(zap_bigint_from_i64(-1),
              zap_big_make(1, multilimbs, 3))) == -1, "multi-limb odd exponent");
    CHECK(zap_bigint_to_i64(zap_bigint_pow(zap_bigint_from_i64(0), zap_bigint_from_i64(0))) == 1,
          "zero to the zero power remains one for bigint");

    const char *invalid[] = {"", "+", "-", "_", "-___", "0x", "+0x_", "0b", "-0o", "0b2"};
    for (size_t i = 0; i < sizeof invalid / sizeof invalid[0]; ++i) {
        check_parse_raises(invalid[i]);
    }
    const char *zeros[] = {"0", "-0", "+00", "0b0", "-0x_0", "0o00_"};
    for (size_t i = 0; i < sizeof zeros / sizeof zeros[0]; ++i) {
        const ZapBigInt *z = zap_big_parse_chars(zeros[i], (int64_t)strlen(zeros[i]));
        CHECK(z->sign == 0 && z->n == 0, "bigint(%s) must be canonical zero", zeros[i]);
    }
    CHECK(zap_bigint_to_i64(zap_big_parse_chars("-0x_ff", 6)) == -255,
          "a prefixed integer can include separators");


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

    check_to_f64();

    printf("zapbigint_test: %d passed, %d failed\n", zb_pass, zb_fail);
    return zb_fail == 0 ? 0 : 1;
}
