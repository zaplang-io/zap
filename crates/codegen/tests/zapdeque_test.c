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
    if (!setjmp(thrown)) {
        zap_deque_del(d, -4);
        assert(0);
    }
    assert(exception == ZAP_EXC_INDEX_ERROR);
    assert(zap_deque_len(d) == 3);
}

int main(void) {
    test_limits();
    test_wrapped_index();
    test_mutation_and_copy();
    while (allocation_count) free(allocations[--allocation_count]);
    return 0;
}
