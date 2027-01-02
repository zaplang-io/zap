/* ---- bisect: binary search / sorted insert over a sorted ZapList[T] ------
 * Generic over any `Comparable` element (#983): the list stores element words
 * and `kind` (BISECT_ELEM_*) selects the ordering — integer, lexical string, or
 * IEEE float total order — reusing the same comparators as `heap`. */
enum { BISECT_ELEM_I64 = 0, BISECT_ELEM_STR = 1, BISECT_ELEM_F64 = 2, BISECT_ELEM_FN = 3 };

/* An ordered-value-struct comparator (zaplang-io/zap#2339): the element type's
 * three-way `__cmp__` (D-0047), `int64 __cmp__(void *a, void *b)` → -1/0/+1. */
typedef int64_t (*ZapBisectCmpFn)(void *, void *);

/* Three-way compare of two element words under the bisect ordering. For
 * BISECT_ELEM_FN (an ordered value struct) `a`/`b` are struct pointer words
 * handed straight to the element `__cmp__` (`cmpfn`), matching `< <= > >=`,
 * `sort`/`min`/`max` (#2329), and CPython's `bisect` over comparable objects;
 * `cmpfn` is NULL for the word-compare kinds. */
static int64_t zap_bisect_cmp(int64_t a, int64_t b, int64_t kind, void *cmpfn) {
    if (kind == BISECT_ELEM_STR) {
        return zap_str_cmp((void *)(intptr_t)a, (void *)(intptr_t)b);
    } else if (kind == BISECT_ELEM_F64) {
        return zap_f64_total_cmp(zap_f64_from_bits(a), zap_f64_from_bits(b));
    } else if (kind == BISECT_ELEM_FN) {
        return ((ZapBisectCmpFn)cmpfn)((void *)(intptr_t)a, (void *)(intptr_t)b);
    }
    return (a < b) ? -1 : (a > b ? 1 : 0);
}

/* The BISECT_ELEM_FN path calls BACK into compiled Zap (`__cmp__`), unlike the
 * word-compare kinds (GC leaves). A moving collector may therefore run at the
 * callback's safepoint. The search value `x` and the list header `l` are held as
 * plain C locals across the callbacks, which conservatively pins the structs
 * they reference (the same guarantee a struct-keyed dict relies on when a KEY_FN
 * `__eq__` probe holds the incoming key); the backing buffer, reached only
 * through `l->data`, may still relocate, so every element access RE-READS
 * `l->data[mid]` fresh (as the loops already do). `cmpfn` is a code pointer
 * (relocation-immune). */
int64_t zap_bisect_float_cmp(double a, double b) {
    return zap_f64_total_cmp(a, b);
}

void zap_bisect_validate_lo(int64_t lo) {
    if (lo < 0) {
        const char msg[] = "lo must be non-negative";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, sizeof(msg) - 1));
    }
}

void zap_bisect_validate_length(int64_t len) {
    if (len < 0) {
        const char msg[] = "__len__() must return a non-negative value";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, sizeof(msg) - 1));
    }
}

void zap_bisect_check_probe(int64_t index, int64_t len) {
    if (index < 0 || index >= len) {
        const char msg[] = "bisect index out of range";
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(msg, sizeof(msg) - 1));
    }
}

static int64_t zap_bisect_left_impl(ZapList *l, int64_t x, int64_t lo, int64_t hi,
                                    int64_t kind, void *cmpfn) {
    zap_bisect_validate_lo(lo);
    if (hi == -1) hi = l->len;
    while (lo < hi) {
        int64_t mid = lo + (hi - lo) / 2;
        zap_bisect_check_probe(mid, l->len);
        if (zap_bisect_cmp(l->data[mid], x, kind, cmpfn) < 0) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    return lo;
}

static int64_t zap_bisect_right_impl(ZapList *l, int64_t x, int64_t lo, int64_t hi,
                                     int64_t kind, void *cmpfn) {
    zap_bisect_validate_lo(lo);
    if (hi == -1) hi = l->len;
    while (lo < hi) {
        int64_t mid = lo + (hi - lo) / 2;
        zap_bisect_check_probe(mid, l->len);
        if (zap_bisect_cmp(x, l->data[mid], kind, cmpfn) < 0) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    return lo;
}

/* Insert word `v` at `idx`, shifting the tail right by one (growing if full). */
static void zap_list_insert_at(ZapList *l, int64_t idx, int64_t v, uint8_t elem_is_ptr) {
    // An empty list starts with elem_ptr clear. Tag the pointer slots before
    // publishing the new element so Immix traces and forwards the reference.
    if (elem_is_ptr) l->elem_ptr = 1;
    // An empty search window can return a lo beyond the end.
    if (idx > l->len) idx = l->len;
    if (l->len == l->cap) {
        zap_list_grow(l);
    }
    if (idx < l->len) {
        memmove(&l->data[idx + 1], &l->data[idx], (size_t)(l->len - idx) * sizeof(int64_t));
    }
    l->data[idx] = v;
    l->len++;
}

/* Element-typed entry points (#983). Each reinterprets the search value to the
 * element word and selects the matching comparator kind, mirroring `heap`'s
 * `_i64` / `_ptr` / `_f64` suffixing (a `str` element is a `ptr` word compared by
 * bytes; an `f64` element is a reinterpreted double ordered by total order). */
int64_t zap_bisect_left_i64(void *l, int64_t x, int64_t lo, int64_t hi) {
    return zap_bisect_left_impl((ZapList *)l, x, lo, hi, BISECT_ELEM_I64, NULL);
}
int64_t zap_bisect_left_ptr(void *l, void *x, int64_t lo, int64_t hi) {
    return zap_bisect_left_impl((ZapList *)l, (int64_t)(intptr_t)x, lo, hi, BISECT_ELEM_STR, NULL);
}
int64_t zap_bisect_left_f64(void *l, double x, int64_t lo, int64_t hi) {
    return zap_bisect_left_impl((ZapList *)l, zap_f64_bits(x), lo, hi, BISECT_ELEM_F64, NULL);
}
int64_t zap_bisect_right_i64(void *l, int64_t x, int64_t lo, int64_t hi) {
    return zap_bisect_right_impl((ZapList *)l, x, lo, hi, BISECT_ELEM_I64, NULL);
}
int64_t zap_bisect_right_ptr(void *l, void *x, int64_t lo, int64_t hi) {
    return zap_bisect_right_impl((ZapList *)l, (int64_t)(intptr_t)x, lo, hi, BISECT_ELEM_STR, NULL);
}
int64_t zap_bisect_right_f64(void *l, double x, int64_t lo, int64_t hi) {
    return zap_bisect_right_impl((ZapList *)l, zap_f64_bits(x), lo, hi, BISECT_ELEM_F64, NULL);
}

void zap_bisect_insort_left_i64(void *l, int64_t x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    zap_list_insert_at(list, zap_bisect_left_impl(list, x, lo, hi, BISECT_ELEM_I64, NULL), x, 0);
}
void zap_bisect_insort_left_ptr(void *l, void *x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    int64_t w = (int64_t)(intptr_t)x;
    zap_list_insert_at(list, zap_bisect_left_impl(list, w, lo, hi, BISECT_ELEM_STR, NULL), w, 1);
}
void zap_bisect_insort_left_f64(void *l, double x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    int64_t w = zap_f64_bits(x);
    zap_list_insert_at(list, zap_bisect_left_impl(list, w, lo, hi, BISECT_ELEM_F64, NULL), w, 0);
}
void zap_bisect_insort_right_i64(void *l, int64_t x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    zap_list_insert_at(list, zap_bisect_right_impl(list, x, lo, hi, BISECT_ELEM_I64, NULL), x, 0);
}
void zap_bisect_insort_right_ptr(void *l, void *x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    int64_t w = (int64_t)(intptr_t)x;
    zap_list_insert_at(list, zap_bisect_right_impl(list, w, lo, hi, BISECT_ELEM_STR, NULL), w, 1);
}
void zap_bisect_insort_right_f64(void *l, double x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    int64_t w = zap_f64_bits(x);
    zap_list_insert_at(list, zap_bisect_right_impl(list, w, lo, hi, BISECT_ELEM_F64, NULL), w, 0);
}

/* Ordered-value-struct bisect (zaplang-io/zap#2339): `x` is a struct pointer and
 * `cmpfn` the element type's `__cmp__` comparator. These order by `__cmp__`
 * instead of a raw word, so `list[Pt @derive(Ord)]` is searchable/insertable
 * like `list[int64]`. A hand-written `__cmp__` may raise; the caller `invoke`s
 * these so a surrounding `try` catches (the runtime is built -fexceptions, #841).
 * The insort forms do the insert AFTER the search's last callback, so caching
 * `list->data` inside `zap_list_insert_at` is safe (no callback runs there). */
int64_t zap_bisect_left_fn(void *l, void *x, int64_t lo, int64_t hi, void *cmpfn) {
    return zap_bisect_left_impl((ZapList *)l, (int64_t)(intptr_t)x, lo, hi, BISECT_ELEM_FN, cmpfn);
}
int64_t zap_bisect_right_fn(void *l, void *x, int64_t lo, int64_t hi, void *cmpfn) {
    return zap_bisect_right_impl((ZapList *)l, (int64_t)(intptr_t)x, lo, hi, BISECT_ELEM_FN, cmpfn);
}
void zap_bisect_insort_left_fn(void *l, void *x, int64_t lo, int64_t hi, void *cmpfn) {
    ZapList *list = (ZapList *)l;
    int64_t w = (int64_t)(intptr_t)x;
    zap_list_insert_at(list, zap_bisect_left_impl(list, w, lo, hi, BISECT_ELEM_FN, cmpfn), w, 1);
}
void zap_bisect_insort_right_fn(void *l, void *x, int64_t lo, int64_t hi, void *cmpfn) {
    ZapList *list = (ZapList *)l;
    int64_t w = (int64_t)(intptr_t)x;
    zap_list_insert_at(list, zap_bisect_right_impl(list, w, lo, hi, BISECT_ELEM_FN, cmpfn), w, 1);
}

/* First-class ranges store arithmetic metadata only. Unsigned distance and
 * step magnitude cover the full int64 domain without overflow or __int128.
 * `stop` is kept as written (or as a slice computed it) only so the value
 * renders like CPython's `range(start, stop[, step])` (#2662); `len` is what
 * every other operation reads. */
typedef struct {
    int64_t start;
    int64_t step;
    uint64_t len;
    int64_t stop;
} ZapRange;

void *zap_range_new(int64_t start, int64_t stop, int64_t step) {
    if (step == 0) {
        const char msg[] = "range() arg 3 must not be zero";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, sizeof(msg) - 1));
    }
    uint64_t len = 0;
    if (step > 0 && start < stop) {
        len = 1 + ((uint64_t)stop - (uint64_t)start - 1) / (uint64_t)step;
    } else if (step < 0 && start > stop) {
        len = 1 + ((uint64_t)start - (uint64_t)stop - 1) / (0 - (uint64_t)step);
    }
    ZapRange *r = zap_buf(sizeof(*r));
    *r = (ZapRange){start, step, len, stop};
    return r;
}

int64_t zap_range_len(void *range) {
    const ZapRange *r = range;
    if (r->len > INT64_MAX) {
        const char msg[] = "range length does not fit in int64";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR, zap_str_new(msg, sizeof(msg) - 1));
    }
    return (int64_t)r->len;
}

/* `x in range(...)` for an integer probe (#2641): O(1) arithmetic, like
 * CPython, instead of a scan. `x_unsigned` marks a `uint64` probe passed as its
 * bit pattern, so a value above INT64_MAX (negative here) is never a member. */
int64_t zap_range_contains(void *range, int64_t x, int64_t x_unsigned) {
    const ZapRange *r = range;
    if (r->len == 0 || (x_unsigned && x < 0)) {
        return 0;
    }
    uint64_t diff;
    uint64_t step;
    if (r->step > 0) {
        if (x < r->start) {
            return 0;
        }
        diff = (uint64_t)x - (uint64_t)r->start;
        step = (uint64_t)r->step;
    } else {
        if (x > r->start) {
            return 0;
        }
        diff = (uint64_t)r->start - (uint64_t)x;
        step = 0 - (uint64_t)r->step;
    }
    if (diff % step != 0) {
        return 0;
    }
    return diff / step < r->len ? 1 : 0;
}

int64_t zap_range_get(void *range, int64_t index) {
    const ZapRange *r = range;
    uint64_t i = index < 0 ? r->len + (uint64_t)index : (uint64_t)index;
    if (i >= r->len) {
        const char msg[] = "range index out of range";
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(msg, sizeof(msg) - 1));
    }
    uint64_t bits = (uint64_t)r->start + i * (uint64_t)r->step;
    int64_t result;
    memcpy(&result, &bits, sizeof(result));
    return result;
}

/* One slice bound resolved against a length `n`, like CPython's
 * PySlice_AdjustIndices: a negative bound counts from the end, and a bound
 * past either end clamps to it (to -1 / n - 1 for a negative step). */
static int64_t zap_range_slice_bound(int64_t v, int64_t n, int64_t step) {
    if (v < 0) {
        v += n;
        if (v < 0) {
            v = step < 0 ? -1 : 0;
        }
    } else if (v >= n) {
        v = step < 0 ? n - 1 : n;
    }
    return v;
}

/* `r.start + i * r.step` into `*out`; nonzero when the exact value is
 * outside int64. `i` may be -1 or `len` (a slice's bound just past an end),
 * where `i * r.step` alone can leave int64 though the sum does not. */
static int zap_range_at(const ZapRange *r, int64_t i, int64_t *out) {
#ifdef __SIZEOF_INT128__
    __int128 v = (__int128)r->start + (__int128)i * (__int128)r->step;
    if (v < INT64_MIN || v > INT64_MAX) {
        return 1;
    }
    *out = (int64_t)v;
    return 0;
#else
    int64_t off;
    return __builtin_mul_overflow(i, r->step, &off) || __builtin_add_overflow(r->start, off, out);
#endif
}

static _Noreturn void zap_range_slice_overflow(void) {
    const char msg[] = "range slice bounds do not fit in int64";
    zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR, zap_str_new(msg, sizeof(msg) - 1));
    abort(); /* unreachable: zap_panic_typed unwinds */
}

/* `r[lo:hi:step]` (#2662): a new range, like CPython's `compute_slice` in
 * rangeobject.c. The slice is resolved against `len(r)` into index bounds
 * `i0`, `i1` and step `k`; the result is
 * `range(r.start + i0 * r.step, r.start + i1 * r.step, r.step * k)`, whose
 * length is the number of selected indices. A zero step raises ValueError. A
 * range longer than int64, or a result bound or step outside int64 (CPython has
 * no such limit), raises OverflowError. */
void *zap_range_slice(void *range, int64_t lo, int64_t hi, int64_t step, int64_t has_lo,
                      int64_t has_hi, int64_t has_step) {
    const ZapRange *r = range;
    int64_t k = has_step ? step : 1;
    if (k == 0) {
        const char msg[] = "slice step cannot be zero";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, sizeof(msg) - 1));
    }
    int64_t n = zap_range_len(range);
    int64_t i0;
    int64_t i1;
    if (k > 0) {
        i0 = has_lo ? zap_range_slice_bound(lo, n, k) : 0;
        i1 = has_hi ? zap_range_slice_bound(hi, n, k) : n;
    } else {
        i0 = has_lo ? zap_range_slice_bound(lo, n, k) : n - 1;
        i1 = has_hi ? zap_range_slice_bound(hi, n, k) : -1;
    }
    uint64_t count = 0;
    if (k > 0 && i0 < i1) {
        count = 1 + ((uint64_t)i1 - (uint64_t)i0 - 1) / (uint64_t)k;
    } else if (k < 0 && i0 > i1) {
        count = 1 + ((uint64_t)i0 - (uint64_t)i1 - 1) / (0 - (uint64_t)k);
    }
    int64_t start;
    int64_t stop;
    int64_t nstep;
    if (zap_range_at(r, i0, &start) || zap_range_at(r, i1, &stop) ||
        __builtin_mul_overflow(r->step, k, &nstep)) {
        zap_range_slice_overflow();
    }
    ZapRange *out = zap_buf(sizeof(*out));
    *out = (ZapRange){start, nstep, count, stop};
    return out;
}

/* `str(r)` / `repr(r)` / `print(r)` (#2662): CPython's form, `range(0, 5)`
 * for a unit step and `range(0, 10, 2)` otherwise. */
void *zap_range_repr(void *range) {
    const ZapRange *r = range;
    char buf[96];
    int len;
    if (r->step == 1) {
        len = snprintf(buf, sizeof(buf), "range(%lld, %lld)", (long long)r->start,
                       (long long)r->stop);
    } else {
        len = snprintf(buf, sizeof(buf), "range(%lld, %lld, %lld)", (long long)r->start,
                       (long long)r->stop, (long long)r->step);
    }
    return zap_str_new(buf, (size_t)len);
}
