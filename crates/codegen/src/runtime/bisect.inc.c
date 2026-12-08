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

void zap_bisect_check_probe(int64_t index, int64_t len) {
    if (index >= len) {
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
static void zap_list_insert_at(ZapList *l, int64_t idx, int64_t v) {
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
    zap_list_insert_at(list, zap_bisect_left_impl(list, x, lo, hi, BISECT_ELEM_I64, NULL), x);
}
void zap_bisect_insort_left_ptr(void *l, void *x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    int64_t w = (int64_t)(intptr_t)x;
    zap_list_insert_at(list, zap_bisect_left_impl(list, w, lo, hi, BISECT_ELEM_STR, NULL), w);
}
void zap_bisect_insort_left_f64(void *l, double x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    int64_t w = zap_f64_bits(x);
    zap_list_insert_at(list, zap_bisect_left_impl(list, w, lo, hi, BISECT_ELEM_F64, NULL), w);
}
void zap_bisect_insort_right_i64(void *l, int64_t x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    zap_list_insert_at(list, zap_bisect_right_impl(list, x, lo, hi, BISECT_ELEM_I64, NULL), x);
}
void zap_bisect_insort_right_ptr(void *l, void *x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    int64_t w = (int64_t)(intptr_t)x;
    zap_list_insert_at(list, zap_bisect_right_impl(list, w, lo, hi, BISECT_ELEM_STR, NULL), w);
}
void zap_bisect_insort_right_f64(void *l, double x, int64_t lo, int64_t hi) {
    ZapList *list = (ZapList *)l;
    int64_t w = zap_f64_bits(x);
    zap_list_insert_at(list, zap_bisect_right_impl(list, w, lo, hi, BISECT_ELEM_F64, NULL), w);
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
    zap_list_insert_at(list, zap_bisect_left_impl(list, w, lo, hi, BISECT_ELEM_FN, cmpfn), w);
}
void zap_bisect_insort_right_fn(void *l, void *x, int64_t lo, int64_t hi, void *cmpfn) {
    ZapList *list = (ZapList *)l;
    int64_t w = (int64_t)(intptr_t)x;
    zap_list_insert_at(list, zap_bisect_right_impl(list, w, lo, hi, BISECT_ELEM_FN, cmpfn), w);
}

