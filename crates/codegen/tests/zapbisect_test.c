/* Exercise the production runtime fragment with a minimal exception harness. */
#include <assert.h>
#include <math.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    int64_t len;
    int64_t cap;
    int64_t *data;
    uint8_t elem_ptr;
} ZapList;

typedef struct {
    int64_t len;
    const char *data;
} TestStr;

enum { ZAP_EXC_VALUE_ERROR = 3, ZAP_EXC_INDEX_ERROR = 6, ZAP_EXC_OVERFLOW_ERROR = 25 };
static jmp_buf thrown;
static int64_t exception;
static ZapList list;

static void *zap_str_new(const char *data, size_t len) {
    static TestStr message;
    message = (TestStr){(int64_t)len, data};
    return &message;
}

static _Noreturn void zap_panic_typed(int64_t kind, void *message) {
    assert(message);
    exception = kind;
    longjmp(thrown, 1);
}

static void zap_list_grow(ZapList *l) {
    l->cap = l->cap ? l->cap * 2 : 4;
    l->data = realloc(l->data, (size_t)l->cap * sizeof(*l->data));
    assert(l->data);
}

static int64_t zap_str_cmp(const void *a, const void *b) {
    const TestStr *x = a;
    const TestStr *y = b;
    int64_t n = x->len < y->len ? x->len : y->len;
    int result = memcmp(x->data, y->data, (size_t)n);
    return result != 0 ? result : x->len - y->len;
}

static int64_t zap_f64_bits(double x) {
    int64_t bits;
    memcpy(&bits, &x, sizeof(bits));
    return bits;
}

static double zap_f64_from_bits(int64_t bits) {
    double x;
    memcpy(&x, &bits, sizeof(x));
    return x;
}

static int64_t zap_f64_total_cmp(double a, double b) {
    if (isnan(a)) return !isnan(b);
    if (isnan(b)) return -1;
    return (a > b) - (a < b);
}

static void *zap_buf(int64_t size) {
    void *p = malloc((size_t)size);
    assert(p);
    return p;
}

#include "../src/runtime/bisect.inc.c"

static void test_bounds(void) {
    const int64_t input[] = {1, 3, 3, 5, 7};
    list.len = list.cap = 5;
    list.data = malloc(sizeof(input));
    assert(list.data);
    memcpy(list.data, input, sizeof(input));
    assert(zap_bisect_left_i64(&list, 3, 0, -1) == 1);
    assert(zap_bisect_right_i64(&list, 3, 0, -1) == 3);
    assert(zap_bisect_left_i64(&list, 3, 2, 4) == 2);
    assert(zap_bisect_right_i64(&list, 3, 0, 2) == 2);
    assert(zap_bisect_right_i64(&list, 0, 0, 6) == 0);
    assert(zap_bisect_left_i64(&list, 3, INT64_MAX, 1) == INT64_MAX);

    if (!setjmp(thrown)) {
        zap_bisect_insort_left_i64(&list, 3, -1, -1);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
    if (!setjmp(thrown)) {
        zap_bisect_insort_right_i64(&list, 3, 0, INT64_MAX);
        abort();
    }
    assert(exception == ZAP_EXC_INDEX_ERROR);
    assert(list.len == 5 && memcmp(list.data, input, sizeof(input)) == 0);
    zap_bisect_insort_right_i64(&list, 8, INT64_MAX, 0);
    assert(list.len == 6 && list.data[5] == 8);
    zap_bisect_insort_left_i64(&list, 2, 0, 3);
    assert(list.len == 7 && list.data[1] == 2 && list.data[6] == 8);
    free(list.data);

    list = (ZapList){0};
    assert(zap_bisect_right_i64(&list, 1, 0, -1) == 0);
    zap_bisect_insort_left_i64(&list, 1, 4, -1);
    assert(list.len == 1 && list.data[0] == 1);
    assert(list.elem_ptr == 0);
    free(list.data);
}

static int64_t reverse_cmp(void *a, void *b) {
    return *(int64_t *)b - *(int64_t *)a;
}

static void test_typed_probes(void) {
    TestStr a = {3, "a\0a"}, b = {3, "a\0b"}, c = {3, "a\0c"};
    int64_t strings[] = {(int64_t)(intptr_t)&a, (int64_t)(intptr_t)&b, (int64_t)(intptr_t)&c};
    ZapList bytes = {.len = 3, .cap = 3, .data = strings, .elem_ptr = 1};
    assert(zap_bisect_left_ptr(&bytes, &b, 0, -1) == 1);
    assert(zap_bisect_right_ptr(&bytes, &b, 0, -1) == 2);

    int64_t floats[] = {zap_f64_bits(-0.0), zap_f64_bits(0.0), zap_f64_bits(NAN)};
    ZapList f64 = {.len = 3, .cap = 3, .data = floats};
    assert(zap_bisect_left_f64(&f64, 0.0, 0, -1) == 0);
    assert(zap_bisect_right_f64(&f64, -0.0, 0, -1) == 2);
    assert(zap_bisect_left_f64(&f64, NAN, 0, -1) == 2);
    assert(zap_bisect_right_f64(&f64, NAN, 0, -1) == 3);

    int64_t one = 1, two = 2, three = 3;
    int64_t words[] = {(int64_t)(intptr_t)&three, (int64_t)(intptr_t)&two, (int64_t)(intptr_t)&one};
    ZapList custom = {.len = 3, .cap = 3, .data = words, .elem_ptr = 1};
    assert(zap_bisect_left_fn(&custom, &two, 0, -1, (void *)reverse_cmp) == 1);
    assert(zap_bisect_right_fn(&custom, &two, 0, -1, (void *)reverse_cmp) == 2);
}

static void test_pointer_insertion(void) {
    TestStr key = {3, "a\0b"};
    typedef void (*PtrInsert)(void *, void *, int64_t, int64_t);
    const PtrInsert ptr_inserts[] = {zap_bisect_insort_left_ptr, zap_bisect_insort_right_ptr};
    for (size_t i = 0; i < sizeof(ptr_inserts) / sizeof(ptr_inserts[0]); ++i) {
        ZapList empty = {0};
        ptr_inserts[i](&empty, &key, 0, -1);
        assert(empty.elem_ptr == 1 && empty.len == 1);
        assert((void *)(intptr_t)empty.data[0] == &key);
        free(empty.data);
    }

    int64_t value = 42;
    typedef void (*FnInsert)(void *, void *, int64_t, int64_t, void *);
    const FnInsert fn_inserts[] = {zap_bisect_insort_left_fn, zap_bisect_insort_right_fn};
    for (size_t i = 0; i < sizeof(fn_inserts) / sizeof(fn_inserts[0]); ++i) {
        ZapList empty = {0};
        fn_inserts[i](&empty, &value, 0, -1, (void *)reverse_cmp);
        assert(empty.elem_ptr == 1 && empty.len == 1);
        assert((void *)(intptr_t)empty.data[0] == &value);
        free(empty.data);
    }

    list = (ZapList){0};
    if (!setjmp(thrown)) {
        zap_bisect_insort_left_ptr(&list, &key, 0, 1);
        abort();
    }
    assert(exception == ZAP_EXC_INDEX_ERROR);
    assert(list.elem_ptr == 0 && list.len == 0 && list.data == NULL);
}

static void test_range(void) {
    ZapRange *ascending = zap_range_new(INT64_MIN, INT64_MAX, INT64_MAX);
    assert(zap_range_len(ascending) == 3);
    assert(zap_range_get(ascending, 0) == INT64_MIN);
    assert(zap_range_get(ascending, 1) == -1);
    assert(zap_range_get(ascending, -1) == INT64_MAX - 1);
    if (!setjmp(thrown)) {
        zap_range_get(ascending, INT64_MIN);
        abort();
    }
    assert(exception == ZAP_EXC_INDEX_ERROR);
    free(ascending);
    ZapRange *descending = zap_range_new(INT64_MAX, INT64_MIN, INT64_MIN);
    assert(zap_range_len(descending) == 2);
    assert(zap_range_get(descending, -1) == -1);
    free(descending);

    ZapRange *large = zap_range_new(INT64_MIN, INT64_MAX, 1);
    assert(zap_range_get(large, -1) == INT64_MAX - 1);
    if (!setjmp(thrown)) {
        zap_range_len(large);
        abort();
    }
    assert(exception == ZAP_EXC_OVERFLOW_ERROR);
    free(large);

    if (!setjmp(thrown)) {
        zap_range_new(0, 1, 0);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
}

/* `zap_range_contains` (#2641) agrees with a scan of the range for every
 * probe near the ends, for ascending, descending, empty and wide ranges. */
static int range_scan_contains(ZapRange *r, int64_t x) {
    for (uint64_t i = 0; i < r->len; i++) {
        if (zap_range_get(r, (int64_t)i) == x) {
            return 1;
        }
    }
    return 0;
}

static void test_range_contains(void) {
    const int64_t bounds[][3] = {
        {0, 10, 1},  {0, 10, 3},   {10, 0, -1}, {10, 0, -3}, {-5, 5, 2},
        {5, -5, -2}, {0, 0, 1},    {3, 1, 1},   {1, 3, -1},  {-7, -1, 3},
        {0, 1, 5},   {7, 8, -100},
    };
    for (size_t b = 0; b < sizeof(bounds) / sizeof(bounds[0]); b++) {
        ZapRange *r = zap_range_new(bounds[b][0], bounds[b][1], bounds[b][2]);
        for (int64_t x = -15; x <= 15; x++) {
            assert(zap_range_contains(r, x, 0) == range_scan_contains(r, x));
            assert(zap_range_contains(r, x, x >= 0) == range_scan_contains(r, x));
        }
        free(r);
    }

    /* Extremes: no overflow in the distance or the step. */
    ZapRange *full = zap_range_new(INT64_MIN, INT64_MAX, INT64_MAX);
    assert(zap_range_contains(full, INT64_MIN, 0) == 1);
    assert(zap_range_contains(full, -1, 0) == 1);
    assert(zap_range_contains(full, INT64_MAX - 1, 0) == 1);
    assert(zap_range_contains(full, INT64_MAX, 0) == 0);
    assert(zap_range_contains(full, 0, 0) == 0);
    free(full);
    ZapRange *down = zap_range_new(INT64_MAX, INT64_MIN, INT64_MIN);
    assert(zap_range_contains(down, INT64_MAX, 0) == 1);
    assert(zap_range_contains(down, -1, 0) == 1);
    assert(zap_range_contains(down, INT64_MIN, 0) == 0);
    free(down);
    ZapRange *huge = zap_range_new(INT64_MIN, INT64_MAX, 1);
    assert(zap_range_contains(huge, INT64_MIN, 0) == 1);
    assert(zap_range_contains(huge, 0, 0) == 1);
    assert(zap_range_contains(huge, INT64_MAX - 1, 0) == 1);
    assert(zap_range_contains(huge, INT64_MAX, 0) == 0);
    /* A uint64 probe above INT64_MAX arrives as a negative bit pattern. */
    assert(zap_range_contains(huge, -1, 1) == 0);
    assert(zap_range_contains(huge, -1, 0) == 1);
    free(huge);
}

int main(void) {
    test_bounds();
    test_range_contains();
    test_typed_probes();
    test_pointer_insertion();
    test_range();
    return 0;
}
