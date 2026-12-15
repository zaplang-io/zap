/* Compile the production ring implementation with stand-alone runtime stubs. */
#include <assert.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { ZAP_TD_DEQUE, ZAP_EXC_INDEX_ERROR, ZAP_EXC_VALUE_ERROR, ZAP_EXC_MEMORY_ERROR };
enum { DEQUE_ELEM_I64, DEQUE_ELEM_PTR, DEQUE_ELEM_F64 };

typedef struct { int64_t size, kind, count; const void *fields; } ZapTypeDesc;
typedef struct {
    int64_t maxlen, cap, head, len, kind;
    int64_t *data;
} ZapDeque;
typedef struct { size_t len; int64_t data[32]; } TestList;

static jmp_buf thrown;
static int exception;
static void *allocations[128];
static size_t allocation_count;

static void *zap_ptrbuf(int64_t bytes) {
    assert(bytes > 0 && allocation_count < 128);
    void *allocation = calloc(1, (size_t)bytes);
    assert(allocation);
    allocations[allocation_count++] = allocation;
    return allocation;
}

static void *zap_obj(const ZapTypeDesc *desc) { return zap_ptrbuf(desc->size); }
static void *zap_str_new(const char *text, int64_t size) {
    assert(text && size > 0);
    return NULL;
}
static _Noreturn void zap_panic_typed(int code, void *message) {
    (void)message;
    exception = code;
    longjmp(thrown, 1);
}
static int64_t zap_f64_bits(double value) {
    int64_t word;
    memcpy(&word, &value, sizeof word);
    return word;
}
static double zap_f64_from_bits(int64_t word) {
    double value;
    memcpy(&value, &word, sizeof value);
    return value;
}
static void *zap_list_new(void) { return zap_ptrbuf(sizeof(TestList)); }
static void zap_list_push_i64(void *list, int64_t word) {
    TestList *out = list;
    assert(out->len < 32);
    out->data[out->len++] = word;
}
static void zap_list_push_ptr(void *list, void *ptr) {
    zap_list_push_i64(list, (int64_t)(intptr_t)ptr);
}
static void zap_list_push_f64(void *list, double value) {
    zap_list_push_i64(list, zap_f64_bits(value));
}

#include "../src/runtime/deque.inc.c"

static void test_limits(void) {
    if (!setjmp(thrown)) {
        zap_deque_bounded(INT64_MIN, DEQUE_ELEM_I64);
        assert(0);
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);

    void *zero = zap_deque_bounded(0, DEQUE_ELEM_I64);
    zap_deque_append_i64(zero, 1);
    zap_deque_appendleft_i64(zero, 2);
    assert(zap_deque_len(zero) == 0 && zap_deque_maxlen(zero) == 0);

    void *huge = zap_deque_bounded(INT64_MAX, DEQUE_ELEM_I64);
    zap_deque_append_i64(huge, 7);
    assert(zap_deque_get_i64(huge, -1) == 7);
    assert(zap_deque_maxlen(huge) == INT64_MAX);
}

static void test_wrapped_index(void) {
    void *ring = zap_deque_bounded(5, DEQUE_ELEM_I64);
    for (int64_t i = 0; i < 8; ++i) zap_deque_append_i64(ring, i);
    assert(zap_deque_len(ring) == 5);
    for (int64_t i = 0; i < 5; ++i) {
        assert(zap_deque_get_i64(ring, i) == i + 3);
        assert(zap_deque_get_i64(ring, i - 5) == i + 3);
    }
    const int64_t bad[] = {INT64_MIN, -6, 5, INT64_MAX};
    for (volatile size_t i = 0; i < sizeof bad / sizeof bad[0]; ++i) {
        if (!setjmp(thrown)) {
            zap_deque_get_i64(ring, bad[i]);
            assert(0);
        }
        assert(exception == ZAP_EXC_INDEX_ERROR);
    }

    void *ptrs = zap_deque_bounded(1, DEQUE_ELEM_PTR);
    zap_deque_append_ptr(ptrs, ring);
    zap_deque_appendleft_ptr(ptrs, ptrs);
    assert(zap_deque_get_ptr(ptrs, -1) == ptrs);
    void *floats = zap_deque_new(DEQUE_ELEM_F64);
    zap_deque_append_f64(floats, 0.5);
    assert(zap_deque_get_f64(floats, -1) == 0.5);
}

static void test_mutation_and_copy(void) {
    void *d = zap_deque_bounded(4, DEQUE_ELEM_I64);
    for (int64_t i = 0; i < 6; ++i) zap_deque_append_i64(d, i);
    zap_deque_rotate(d, INT64_MIN);
    assert(zap_deque_get_i64(d, 0) == 2);
    zap_deque_rotate(d, -1);
    assert(zap_deque_get_i64(d, 0) == 3);
    assert(zap_deque_get_i64(d, -1) == 2);
    zap_deque_del(d, 1);
    zap_deque_set_i64(d, -1, 7);
    zap_deque_reverse(d);
    assert(zap_deque_get_i64(d, 0) == 7);
    assert(zap_deque_get_i64(d, -1) == 3);
    void *copy = zap_deque_copy(d);
    assert(zap_deque_popleft_i64(copy) == 7);
    assert(zap_deque_len(d) == 3 && zap_deque_len(copy) == 2);
    void *joined = zap_deque_concat(d, copy);
    assert(zap_deque_len(joined) == 4);
    assert(zap_deque_get_i64(joined, -2) == 5);
    void *repeat = zap_deque_repeat(d, INT64_MAX);
    assert(zap_deque_len(repeat) == 4);
    assert(zap_deque_get_i64(repeat, 0) == 3);
    assert(zap_deque_get_i64(repeat, 1) == 7);
    assert(zap_deque_len(zap_deque_repeat(d, -2)) == 0);
    void *wide = zap_deque_bounded(INT64_MAX, DEQUE_ELEM_I64);
    zap_deque_append_i64(wide, 1);
    zap_deque_append_i64(wide, 2);
    if (!setjmp(thrown)) {
        zap_deque_repeat(wide, INT64_MAX);
        assert(0);
    }
    assert(exception == ZAP_EXC_MEMORY_ERROR);
    assert(zap_deque_len(wide) == 2);
    if (!setjmp(thrown)) {
        zap_deque_del(d, -4);
        assert(0);
    }
    assert(exception == ZAP_EXC_INDEX_ERROR);
    assert(zap_deque_len(d) == 3);
}

/* Expected contents, read left to right through the public index API. */
static void expect(void *d, const int64_t *want, int64_t n) {
    assert(zap_deque_len(d) == n);
    for (int64_t i = 0; i < n; ++i) {
        assert(zap_deque_get_i64(d, i) == want[i]);
        assert(zap_deque_get_i64(d, i - n) == want[i]);
    }
}

static void test_wraparound(void) {
    /* Unbounded: wrap the head left, then force a regrow while wrapped. */
    void *d = zap_deque_new(DEQUE_ELEM_I64);
    zap_deque_append_i64(d, 1);
    zap_deque_append_i64(d, 2);
    zap_deque_appendleft_i64(d, 0);
    zap_deque_appendleft_i64(d, -1); /* cap 4, head wrapped */
    zap_deque_append_i64(d, 3);      /* regrow re-linearizes */
    const int64_t grown[] = {-1, 0, 1, 2, 3};
    expect(d, grown, 5);
    zap_deque_insert_i64(d, -1, 9);
    zap_deque_insert_i64(d, -100, 8);
    zap_deque_insert_i64(d, 100, 7);
    const int64_t inserted[] = {8, -1, 0, 1, 2, 9, 3, 7};
    expect(d, inserted, 8);
    assert(zap_deque_popleft_i64(d) == 8 && zap_deque_pop_i64(d) == 7);
    zap_deque_del(d, 4); /* right half shifts left */
    zap_deque_del(d, 1); /* left half shifts right */
    const int64_t deleted[] = {-1, 1, 2, 3};
    expect(d, deleted, 4);
    zap_deque_rotate(d, 3);
    const int64_t rotated[] = {1, 2, 3, -1};
    expect(d, rotated, 4);
    zap_deque_rotate(d, -5);
    const int64_t back[] = {2, 3, -1, 1};
    expect(d, back, 4);
    zap_deque_clear(d);
    assert(zap_deque_len(d) == 0);
    zap_deque_rotate(d, 3); /* no-op on empty */
    zap_deque_reverse(d);

    /* Bounded: evict from both ends while the ring is wrapped. */
    void *b = zap_deque_bounded(3, DEQUE_ELEM_I64);
    for (int64_t i = 0; i < 7; ++i) zap_deque_append_i64(b, i); /* 4 5 6 */
    zap_deque_appendleft_i64(b, 3);                             /* 3 4 5 */
    zap_deque_appendleft_i64(b, 2);                             /* 2 3 4 */
    const int64_t evicted[] = {2, 3, 4};
    expect(b, evicted, 3);
    zap_deque_rotate(b, 1); /* full ring: no eviction */
    const int64_t spun[] = {4, 2, 3};
    expect(b, spun, 3);
    if (!setjmp(thrown)) {
        zap_deque_insert_i64(b, 0, 1);
        assert(0);
    }
    assert(exception == ZAP_EXC_INDEX_ERROR);
    expect(b, spun, 3);
    assert(zap_deque_pop_i64(b) == 3);
    zap_deque_insert_i64(b, 0, 1);
    const int64_t refilled[] = {1, 4, 2};
    expect(b, refilled, 3);
    void *small = zap_deque_bounded(1, DEQUE_ELEM_I64);
    zap_deque_append_i64(small, 1);
    zap_deque_appendleft_i64(small, 2);
    zap_deque_append_i64(small, 3);
    const int64_t last[] = {3};
    expect(small, last, 1);
    if (!setjmp(thrown)) {
        zap_deque_pop_i64(zap_deque_new(DEQUE_ELEM_I64));
        assert(0);
    }
    assert(exception == ZAP_EXC_INDEX_ERROR);
    if (!setjmp(thrown)) {
        zap_deque_popleft_i64(zap_deque_new(DEQUE_ELEM_I64));
        assert(0);
    }
    assert(exception == ZAP_EXC_INDEX_ERROR);
}

static void test_in_place_repeat(void) {
    void *d = zap_deque_new(DEQUE_ELEM_I64);
    zap_deque_append_i64(d, 1);
    zap_deque_appendleft_i64(d, 0); /* wrapped head */
    zap_deque_imul(d, 3);           /* same object, new ring */
    const int64_t tripled[] = {0, 1, 0, 1, 0, 1};
    expect(d, tripled, 6);
    zap_deque_append_i64(d, 2); /* the adopted ring stays usable */
    assert(zap_deque_get_i64(d, -1) == 2 && zap_deque_maxlen(d) == -1);
    zap_deque_imul(d, 0);
    assert(zap_deque_len(d) == 0);
    zap_deque_append_i64(d, 5); /* an emptied ring regrows from nothing */
    assert(zap_deque_get_i64(d, 0) == 5);

    void *b = zap_deque_bounded(3, DEQUE_ELEM_I64);
    zap_deque_append_i64(b, 1);
    zap_deque_append_i64(b, 2);
    zap_deque_imul(b, 5); /* keeps the bound and the newest items */
    const int64_t bounded[] = {2, 1, 2};
    expect(b, bounded, 3);
    assert(zap_deque_maxlen(b) == 3);
    zap_deque_imul(b, -1);
    assert(zap_deque_len(b) == 0 && zap_deque_maxlen(b) == 3);
}

int main(void) {
    test_in_place_repeat();
    test_limits();
    test_wraparound();
    test_wrapped_index();
    test_mutation_and_copy();
    while (allocation_count) free(allocations[--allocation_count]);
    return 0;
}
