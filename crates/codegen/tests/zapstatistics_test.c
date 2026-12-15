/* Isolate the statistics kernels from LLVM, GC, and the exception unwinder. */
#include <assert.h>
#include <float.h>
#include <math.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { int64_t len, cap, *data; int elem_ptr; } ZapList;
typedef struct { int64_t len; const char *data; } ZapStr;
enum { ZAP_EXC_STATISTICS_ERROR = 50, ZAP_EXC_RUNTIME_ERROR = 10, ZAP_EXC_OVERFLOW_ERROR = 25 };
enum { ZAP_SORT_I64, ZAP_SORT_STR, ZAP_SORT_F64 };

static jmp_buf handler;
static int thrown;

static void *zap_str_new(const char *text, int64_t len) {
    (void)len;
    return (void *)text;
}

static _Noreturn void zap_panic_typed(int code, void *message) {
    assert(message);
    thrown = code;
    longjmp(handler, 1);
}

static int64_t zap_f64_bits(double value) {
    int64_t bits;
    memcpy(&bits, &value, sizeof bits);
    return bits;
}

static double zap_f64_from_bits(int64_t bits) {
    double value;
    memcpy(&value, &bits, sizeof value);
    return value;
}

static void *zap_list_new(void) {
    ZapList *list = calloc(1, sizeof *list);
    assert(list);
    return list;
}

static void zap_list_push_i64(void *lp, int64_t word) {
    ZapList *list = lp;
    if (list->len == list->cap) {
        list->cap = list->cap ? 2 * list->cap : 4;
        list->data = realloc(list->data, (size_t)list->cap * sizeof(*list->data));
        assert(list->data);
    }
    list->data[list->len++] = word;
}

static void zap_list_push_f64(void *list, double value) {
    zap_list_push_i64(list, zap_f64_bits(value));
}

static void zap_list_push_ptr(void *list, void *value) {
    ((ZapList *)list)->elem_ptr = 1;
    zap_list_push_i64(list, (int64_t)(intptr_t)value);
}

static void free_list(ZapList *list) {
    free(list->data);
    free(list);
}

static uint64_t zap_hash_i64(int64_t value) {
    uint64_t hash = (uint64_t)value;
    hash ^= hash >> 30;
    hash *= UINT64_C(0xbf58476d1ce4e5b9);
    hash ^= hash >> 27;
    return hash;
}

static uint64_t zap_hash_str(const ZapStr *value) {
    uint64_t hash = 0;
    for (int64_t i = 0; i < value->len; i++) {
        hash = hash * 37 + (unsigned char)value->data[i];
    }
    return hash;
}

static int zap_sort_cmp(int64_t a, int64_t b, int64_t kind) {
    if (kind == ZAP_SORT_STR) {
        const ZapStr *x = (void *)(intptr_t)a;
        const ZapStr *y = (void *)(intptr_t)b;
        size_t common = (size_t)(x->len < y->len ? x->len : y->len);
        int cmp = memcmp(x->data, y->data, common);
        return cmp ? cmp : (x->len > y->len) - (x->len < y->len);
    }
    if (kind == ZAP_SORT_F64) {
        double x = zap_f64_from_bits(a), y = zap_f64_from_bits(b);
        return (x > y) - (x < y);
    }
    return (a > b) - (a < b);
}

/* Stand-in for the runtime's existing stable sort, used only on small samples
 * here. The golden checks the real sort and compiler/GC integration. */
static void zap_sort_indices(int64_t *indices, int64_t *scratch, int64_t n,
                             const int64_t *data, int64_t kind, int64_t reverse) {
    (void)scratch;
    assert(!reverse);
    for (int64_t i = 1; i < n; i++) {
        int64_t index = indices[i], j = i;
        while (j > 0 && zap_sort_cmp(data[index], data[indices[j - 1]], kind) < 0) {
            indices[j] = indices[j - 1];
            j--;
        }
        indices[j] = index;
    }
}

#include "../src/runtime/statistics_exact.inc.c"
#include "../src/runtime/statistics.inc.c"

#define WORDS(...) \
    (&(ZapList){.len = sizeof((int64_t[]){__VA_ARGS__}) / sizeof(int64_t), \
                 .data = (int64_t[]){__VA_ARGS__}})
#define F(x) zap_f64_bits(x)
#define EXPECT_ERROR(code, call) do { \
    thrown = 0; \
    if (setjmp(handler) == 0) { \
        (void)(call); \
        assert(!"expected statistics exception"); \
    } \
    assert(thrown == (code)); \
} while (0)

static void test_exact_rounding(void) {
    assert(zap_stats_mean(WORDS(F(0.1), F(0.2), F(0.3)), 1) == 0.2);
    assert(zap_stats_mean(WORDS(F(1.0), F(0x1.0000000000001p0)), 1) == 1.0);
    assert(zap_stats_mean(WORDS(F(0x1.0000000000001p0), F(0x1.0000000000002p0)), 1)
           == 0x1.0000000000002p0);
    assert(zap_stats_mean(WORDS(F(-DBL_TRUE_MIN), F(0.0)), 1) == 0.0);
    assert(signbit(zap_stats_mean(WORDS(F(-DBL_TRUE_MIN), F(0.0)), 1)));
    assert(zap_stats_mean(WORDS(INT64_MIN, INT64_MAX), 0) == -0.5);
    assert(zap_stats_harmonic_mean(WORDS(40, 60), 0) == 48.0);
    EXPECT_ERROR(ZAP_EXC_OVERFLOW_ERROR,
                 zap_stats_harmonic_mean(WORDS(F(DBL_MAX), F(DBL_MAX)), 1));

    ZapList *wide = WORDS(INT64_MAX - 2, INT64_MAX - 1, INT64_MAX);
    assert(zap_stats_variance(wide, 0, 0, 0.0, 0) == 1.0);
    assert(zap_stats_pvariance(wide, 0, 0, 0.0, 0) == 2.0 / 3.0);
    assert(zap_stats_stdev(wide, 0, 0, 0.0, 0) == 1.0);
    assert(zap_stats_pvariance(wide, 0, ZAP_STATS_SIGNED_CENTRE, 0.0, INT64_MAX - 1)
           == 2.0 / 3.0);
    EXPECT_ERROR(ZAP_EXC_OVERFLOW_ERROR,
                 zap_stats_pvariance(WORDS(F(-DBL_MAX)), 1, ZAP_STATS_UNSIGNED_CENTRE,
                                     0.0, UINT64_MAX));
    assert(zap_stats_variance(WORDS(F(0.1), F(0.2), F(0.4)), 1, 0, 0.0, 0)
           == 0.023333333333333334);
    assert(zap_stats_stdev(WORDS(F(0.1), F(0.2), F(0.4)), 1, 0, 0.0, 0)
           == 0.15275252316519466);
    assert(zap_stats_variance(WORDS(1, 2, 3), 0, 1, 0.0, 0) == 7.0);
    assert(zap_stats_pvariance(WORDS(5), 0, 1, -1.0, 0) == 36.0);
    assert(zap_stats_pstdev(WORDS(5), 0, 1, -1.0, 0) == 6.0);
    ZapList *x = WORDS(F(0.1), F(0.2), F(0.4));
    ZapList *y = WORDS(F(0.1), F(0.2), F(0.3));
    assert(zap_stats_linreg_slope(x, 1, y, 1, 0) == 0.6428571428571428);
    assert(zap_stats_linreg_intercept(x, 1, y, 1, 0) == 0.04999999999999999);
    assert(zap_stats_covariance(wide, 0, WORDS(1, 2, 3), 0) == 1.0);
    assert(zap_stats_correlation(wide, 0, WORDS(F(3.0), F(2.0), F(1.0)), 1) == -1.0);
    assert(zap_stats_linreg_slope(wide, 0, WORDS(1, 2, 3), 0, 0) == 1.0);
}

static void test_extremes(void) {
    ZapList *huge = WORDS(F(1e200), F(-1e200));
    ZapList *huge_same = WORDS(F(DBL_MAX), F(DBL_MAX));
    ZapList *tiny = WORDS(F(1e-200), F(2e-200));
    assert(zap_stats_mean(huge_same, 1) == DBL_MAX);
    assert(zap_stats_mean(WORDS(F(DBL_MAX), F(3.0), F(-DBL_MAX)), 1) == 1.0);
    assert(zap_stats_mean(WORDS(F(-INFINITY), F(1.0)), 1) == -INFINITY);
    assert(isnan(zap_stats_mean(WORDS(F(INFINITY), F(-INFINITY)), 1)));
    assert(zap_stats_variance(WORDS(F(INFINITY), F(1.0)), 1, 0, 0.0, 0) == INFINITY);
    assert(zap_stats_pvariance(WORDS(F(-INFINITY)), 1, 0, 0.0, 0) == -INFINITY);
    assert(zap_stats_pstdev(WORDS(F(-INFINITY)), 1, 0, 0.0, 0) == INFINITY);
    assert(isnan(zap_stats_stdev(WORDS(F(NAN), F(1.0)), 1, 0, 0.0, 0)));
    assert(zap_stats_pvariance(huge_same, 1, 0, 0.0, 0) == 0.0);
    assert(zap_stats_stdev(huge, 1, 0, 0.0, 0) == 1.414213562373095e200);
    assert(zap_stats_pstdev(huge, 1, 0, 0.0, 0) == 1e200);
    assert(zap_stats_stdev(tiny, 1, 0, 0.0, 0) == 7.071067811865475e-201);
    assert(zap_stats_pstdev(tiny, 1, 0, 0.0, 0) == 5e-201);
    assert(zap_stats_pstdev(WORDS(F(0.0), F(2 * DBL_TRUE_MIN)), 1, 0, 0.0, 0) == DBL_TRUE_MIN);
    assert(zap_stats_correlation(huge, 1, tiny, 1) == -1.0);
    assert(zap_stats_geometric_mean(WORDS(F(INFINITY), F(1.0)), 1) == INFINITY);
    assert(isnan(zap_stats_geometric_mean(WORDS(F(0.0), F(INFINITY)), 1)));
    assert(zap_stats_harmonic_mean(WORDS(F(DBL_TRUE_MIN), F(1.0)), 1) == 0.0);
    assert(zap_stats_harmonic_mean(WORDS(F(DBL_TRUE_MIN)), 1) == DBL_TRUE_MIN);
    EXPECT_ERROR(ZAP_EXC_OVERFLOW_ERROR, zap_stats_variance(huge, 1, 0, 0.0, 0));
    EXPECT_ERROR(ZAP_EXC_OVERFLOW_ERROR, zap_stats_pvariance(huge, 1, 1, 0.0, 0));
}

static void test_selection_and_errors(void) {
    ZapList empty = {0};
    ZapStr inclusive = {9, "inclusive"};
    ZapStr bad = {3, "bad"};
    ZapStr a = {1, "a"}, other_a = {1, "a"}, b = {1, "b"};
    ZapList *letters = WORDS((intptr_t)&b, (intptr_t)&a, (intptr_t)&other_a);
    assert(zap_stats_mode(letters, ZAP_SORT_STR) == 1);
    assert(zap_stats_median_low(letters, ZAP_SORT_STR) == 2);
    ZapList *modes = zap_stats_multimode(letters, ZAP_SORT_STR);
    assert(modes->len == 1 && modes->elem_ptr && modes->data[0] == (intptr_t)&a);
    free_list(modes);
    modes = zap_stats_multimode(WORDS(F(-0.0), F(2.0), F(0.0)), ZAP_SORT_F64);
    assert(modes->len == 1 && signbit(zap_f64_from_bits(modes->data[0])));
    free_list(modes);
    modes = zap_stats_multimode(WORDS(F(NAN), F(2.0), F(NAN)), ZAP_SORT_F64);
    assert(modes->len == 3 && isnan(zap_f64_from_bits(modes->data[2])));
    free_list(modes);
    modes = zap_stats_multimode(&empty, ZAP_SORT_F64);
    assert(modes->len == 0);
    free_list(modes);
    ZapList *cuts = zap_stats_quantiles(WORDS(5), 0, 4, &inclusive);
    assert(cuts->len == 3 && zap_f64_from_bits(cuts->data[2]) == 5.0);
    free_list(cuts);
    assert(zap_stats_mode(WORDS(INT64_MAX, INT64_MAX - 1, INT64_MAX - 1), ZAP_SORT_I64) == 1);
    assert(zap_stats_median_high(WORDS(INT64_MAX, INT64_MAX - 1), ZAP_SORT_I64) == 0);

    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_mean(&empty, 1));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_fmean(&empty, 0));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_mode(&empty, ZAP_SORT_I64));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_median_low(&empty, ZAP_SORT_STR));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_median_high(&empty, ZAP_SORT_STR));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_quantiles(&empty, 0, 4, &inclusive));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_quantiles(WORDS(1, 2), 0, 0, &inclusive));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_quantiles(WORDS(1, 2), 0, 4, &bad));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_stdev(WORDS(0), 0, 1, 0.0, 0));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_correlation(WORDS(1, 1), 0, WORDS(1, 2), 0));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_covariance(WORDS(1), 0, WORDS(1, 2), 0));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_linreg_slope(WORDS(0, 0), 0, WORDS(1, 2), 0, 1));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_harmonic_mean(WORDS(0, -1), 0));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_geometric_mean(WORDS(-1, 0), 0));
    EXPECT_ERROR(ZAP_EXC_STATISTICS_ERROR, zap_stats_harmonic_mean(WORDS(F(INFINITY), F(INFINITY)), 1));
}

/* The #1827/#1828 widening helper: an int list and a float list both become a
 * fresh list[float64] with identical double values. */
static void test_f64_list(void) {
    ZapList *ints = zap_stats_f64_list(WORDS(1, 2, 3), 0);
    assert(ints->len == 3);
    assert(zap_f64_from_bits(ints->data[0]) == 1.0);
    assert(zap_f64_from_bits(ints->data[2]) == 3.0);
    ZapList *flts = zap_stats_f64_list(WORDS(F(1.5), F(-2.5)), 1);
    assert(flts->len == 2);
    assert(zap_f64_from_bits(flts->data[0]) == 1.5);
    assert(zap_f64_from_bits(flts->data[1]) == -2.5);
    ZapList empty = {.len = 0, .data = NULL};
    ZapList *widened_empty = zap_stats_f64_list(&empty, 1);
    assert(widened_empty->len == 0);
}

int main(void) {
    test_exact_rounding();
    test_extremes();
    test_selection_and_errors();
    test_f64_list();
    return 0;
}
