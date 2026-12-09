/* Exercise the actual runtime fragment with standalone allocation and exceptions. */
#include <assert.h>
#include <math.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { int64_t len, cap, *data; int elem_ptr; } ZapList;
typedef struct { int64_t len; const char *bytes; } TestStr;

enum { ZAP_EXC_INDEX_ERROR = 1, ZAP_EXC_VALUE_ERROR, ZAP_EXC_MEMORY_ERROR };
static jmp_buf thrown;
static int catch_id;
static const int zap_desc_heap = 0;
static void *allocations[4096];
static size_t allocation_count;

static void *zap_ptrbuf(int64_t n) {
    assert(n > 0);
    assert(allocation_count < sizeof allocations / sizeof allocations[0]);
    void *p = calloc(1, (size_t)n);
    assert(p);
    allocations[allocation_count++] = p;
    return p;
}

static void *zap_obj(const int *desc);
static void *zap_list_new(void) { return zap_ptrbuf(sizeof(ZapList)); }
static void zap_list_push(ZapList *list, int64_t value) {
    if (list->len == list->cap) {
        list->cap = list->cap ? list->cap * 2 : 4;
        int64_t *next = zap_ptrbuf(list->cap * (int64_t)sizeof *next);
        if (list->len > 0) {
            memcpy(next, list->data, (size_t)list->len * sizeof *next);
        }
        list->data = next;
    }
    list->data[list->len++] = value;
}
static int64_t zap_str_cmp(const void *a, const void *b) {
    const TestStr *x = a, *y = b;
    int64_t size = x->len < y->len ? x->len : y->len;
    int cmp = memcmp(x->bytes, y->bytes, (size_t)size);
    return cmp ? cmp : (x->len > y->len) - (x->len < y->len);
}
static void *zap_str_new(const char *s, int64_t n) {
    (void)s;
    (void)n;
    return NULL;
}
static _Noreturn void zap_panic_typed(int code, void *message) {
    (void)message;
    catch_id = code;
    longjmp(thrown, 1);
}
static int64_t zap_f64_bits(double d) {
    int64_t bits;
    memcpy(&bits, &d, sizeof bits);
    return bits;
}
static double zap_f64_from_bits(int64_t bits) {
    double d;
    memcpy(&d, &bits, sizeof d);
    return d;
}

#include "../src/runtime/heap.inc.c"

static void *zap_obj(const int *desc) {
    assert(desc == &zap_desc_heap);
    return zap_ptrbuf(sizeof(ZapHeap));
}

static void assert_words(const ZapList *xs, const int64_t *want, int64_t n) {
    assert(xs->len == n);
    for (int64_t i = 0; i < n; i++) {
        assert(xs->data[i] == want[i]);
    }
}

static void test_integer_heap(int64_t dir) {
    int64_t input[] = {7, 1, 4, 4, 5, 0, 8};
    ZapList xs = {.len = 7, .data = input};
    ZapHeap *heap = zap_heap_from_list(&xs, HEAP_ELEM_I64, dir);
    ZapHeap *copy = zap_heap_copy(heap);
    assert(zap_heap_probe_i64(copy, 4, 0));
    assert(!zap_heap_probe_i64(copy, -1, 0));
    assert(zap_heap_probe_i64(copy, 4, 1));
    assert(zap_heap_probe_i64(copy, 4, 0));
    assert(zap_heap_probe_i64(copy, 4, 1));
    assert(!zap_heap_probe_i64(copy, 4, 0));
    if (!setjmp(thrown)) {
        zap_heap_probe_i64(copy, 4, 1);
        assert(0);
    }
    assert(catch_id == ZAP_EXC_VALUE_ERROR);
    assert(copy->len == 5);

    int64_t extra[] = {9, -2, 3, 9};
    ZapList more = {.len = 4, .data = extra};
    zap_heap_extend(copy, &more);
    ZapList empty = {0};
    zap_heap_extend(copy, &empty);
    const int64_t merged[] = {-2, 0, 1, 3, 5, 7, 8, 9, 9};
    for (int64_t i = 0; i < 9; i++) {
        assert(zap_heap_pop_i64(copy) == merged[dir == HEAP_MAX ? 8 - i : i]);
    }
    assert(heap->len == 7);
    zap_heap_clear(heap);
    zap_heap_clear(heap);
    assert(zap_heap_len(heap) == 0);
    assert(zap_heap_pushpop_i64(heap, 20) == 20);
    if (!setjmp(thrown)) {
        zap_heap_replace_i64(heap, 20);
        assert(0);
    }
    assert(catch_id == ZAP_EXC_INDEX_ERROR);
    zap_heap_push_i64(heap, INT64_MIN);
    assert(zap_heap_peek_i64(heap) == INT64_MIN);
    assert(zap_heap_pop_i64(heap) == INT64_MIN);
}

static int64_t compare_first(void *a, void *b) {
    const int64_t x = *(const int64_t *)a, y = *(const int64_t *)b;
    return x == y ? 0 : x < y ? INT64_MIN : INT64_MAX;
}
static int64_t equal_second(void *a, void *b) {
    return ((const int64_t *)a)[1] == ((const int64_t *)b)[1];
}

static void test_selection(void) {
    int64_t input[] = {10, 11, 12, 13, 14};
    int64_t ties[] = {8, 3, 8, 3, 8};
    ZapList xs = {.len = 5, .data = input};
    ZapList keys = {.len = 5, .data = ties};
    const int64_t up[] = {11, 13, 10, 12, 14};
    const int64_t down[] = {10, 12, 14, 11, 13};
    for (int64_t n = -2; n <= 7; n++) {
        int64_t size = n < 0 ? 0 : n > 5 ? 5 : n;
        assert_words(zap_heap_topk_keyed(&xs, &keys, n, HEAP_MIN, HEAP_ELEM_I64, HEAP_ELEM_I64), up, size);
        assert_words(zap_heap_topk_keyed(&xs, &keys, n, HEAP_MAX, HEAP_ELEM_I64, HEAP_ELEM_I64), down, size);
    }

    int64_t a[] = {1, 1}, b[] = {1, 2}, c[] = {0, 3};
    int64_t key_words[] = {(int64_t)(intptr_t)a, (int64_t)(intptr_t)b, (int64_t)(intptr_t)c};
    ZapList ptr_keys = {.len = 3, .data = key_words, .elem_ptr = 1};
    ZapList prefix = {.len = 3, .data = input};
    const int64_t keyed[] = {10, 11, 12};
    assert_words(zap_heap_topk_keyed_cmp(&prefix, &ptr_keys, 3, HEAP_MAX,
                                       (void *)compare_first, HEAP_ELEM_I64), keyed, 3);
    ZapList *ordered = zap_heap_topk_cmp(&ptr_keys, 3, HEAP_MAX, (void *)compare_first);
    assert(ordered->elem_ptr);
    assert_words(ordered, key_words, 3);
    ZapHeap *h = zap_heap_from_list_cmp(&ptr_keys, HEAP_MAX, (void *)compare_first);
    assert(zap_heap_probe_ptr(h, b, 1, (void *)equal_second));
    assert(zap_heap_probe_ptr(h, a, 0, (void *)equal_second));
    assert(!zap_heap_probe_ptr(h, b, 0, (void *)equal_second));
}

static void test_float_and_bytes(void) {
    ZapHeap *floating = zap_heap_new(HEAP_ELEM_F64, HEAP_MIN);
    zap_heap_push_f64(floating, NAN);
    zap_heap_push_f64(floating, -0.0);
    zap_heap_push_f64(floating, INFINITY);
    zap_heap_push_f64(floating, -INFINITY);
    assert(zap_heap_probe_f64(floating, 0.0, 0));
    assert(!zap_heap_probe_f64(floating, NAN, 0));
    assert(zap_heap_pop_f64(floating) == -INFINITY);
    assert(signbit(zap_heap_pop_f64(floating)));
    assert(zap_heap_pop_f64(floating) == INFINITY);
    assert(isnan(zap_heap_pop_f64(floating)));

    TestStr a = {1, "b"}, b = {2, "b\0"}, c = {2, "b\xff"};
    ZapHeap *bytes = zap_heap_new(HEAP_ELEM_STR, HEAP_MAX);
    zap_heap_push_ptr(bytes, &a);
    zap_heap_push_ptr(bytes, &b);
    zap_heap_push_ptr(bytes, &c);
    ZapList *snapshot = zap_heap_items(bytes);
    assert(snapshot->elem_ptr && snapshot->len == 3);
    assert((void *)(intptr_t)snapshot->data[0] == &c);
    assert((void *)(intptr_t)snapshot->data[1] == &b);
    assert(zap_heap_pop_ptr(bytes) == &c);
    assert(zap_heap_pop_ptr(bytes) == &b);
    assert(zap_heap_pop_ptr(bytes) == &a);
}

int main(void) {
    test_integer_heap(HEAP_MIN);
    test_integer_heap(HEAP_MAX);
    test_selection();
    test_float_and_bytes();
    for (size_t i = 0; i < allocation_count; i++) {
        free(allocations[i]);
    }
    return 0;
}
