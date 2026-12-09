/* ---------------------------------------------------------------------------
 * heap[T]: a binary min-heap priority queue (ticket #76, D-0057).
 *
 * A complete binary heap over a growable GC array of 8-byte element words
 * (`int64` values, or `ZapStr` pointer bits). Min-heap by default; the `dir`
 * flag flips the comparator for a max-heap. Elements are *ordered* (not hashed):
 * `int64` words compare numerically, pointer words as `ZapStr` bytes
 * (`zap_str_cmp`). `push` sifts up, `pop` removes the root and sifts down, and
 * `peek` reads the root in constant time. Iteration (`zap_heap_items`) copies the
 * backing array and heap-sorts the copy, yielding priority (root-first) order
 * without disturbing the live heap.
 *
 * An ordered value-struct element (zaplang-io/zap#2338) is HEAP_ELEM_FN: its
 * pointer word is ordered through the element type's `__cmp__` comparator
 * (D-0047), stored on the heap as `cmpfn` exactly how a struct-keyed dict stores
 * its `__hash__`/`__eq__`. Deferred still: float32 elements, and `cmp=` taking an
 * arbitrary comparator function (the surface is a direction selector for now). */
enum { HEAP_ELEM_I64 = 0, HEAP_ELEM_STR = 1, HEAP_ELEM_F64 = 2, HEAP_ELEM_FN = 3 };
enum { HEAP_MIN = 0, HEAP_MAX = 1 };

/* An ordered-value-struct comparator (zaplang-io/zap#2338): the element type's
 * three-way `__cmp__` (D-0047), `int64 __cmp__(void *a, void *b)` -> -1/0/+1. */
typedef int64_t (*ZapHeapCmpFn)(void *, void *);

/* Total order over `double` for ordered float collections (#800). IEEE `<`/`>`
 * leaves NaN unordered (every comparison false), which would break a heap's
 * invariant, so NaN is defined to sort as the GREATEST value (after +inf): in a
 * min-heap it drains last, in a max-heap first. `-0.0` and `+0.0` compare equal
 * (as `==` already gives), so they tie. Returns -1 / 0 / +1. */
int64_t zap_f64_total_cmp(double a, double b) {
    if (a < b) {
        return -1;
    }
    if (a > b) {
        return 1;
    }
    if (a == b) {
        return 0; /* includes -0.0 == +0.0 */
    }
    /* At least one operand is NaN. */
    int an = isnan(a), bn = isnan(b);
    if (an && bn) {
        return 0;
    }
    return an ? 1 : -1; /* NaN is greatest */
}

typedef struct {
    int64_t len;
    int64_t cap;
    int64_t *data; /* `cap` element words */
    int64_t kind;  /* HEAP_ELEM_I64 | HEAP_ELEM_STR | HEAP_ELEM_F64 | HEAP_ELEM_FN */
    int64_t dir;   /* HEAP_MIN | HEAP_MAX */
    /* HEAP_ELEM_FN only (zaplang-io/zap#2338): the element type's `__cmp__`
     * comparator. A static code pointer — NOT a heap object — so the GC tracer
     * ignores it (it traces `data` and, for pointer-element heaps, each element
     * word). NULL for the word-compare kinds. */
    void *cmpfn;
    /* A transient GC root for the one element pulled out of `data` by pop /
     * replace / pushpop while `zap_heap_sift_down` runs. For a HEAP_ELEM_FN heap
     * that sift calls back into compiled `__cmp__`, which may allocate and
     * trigger a collection; the extracted element is no longer in the traced
     * `data[0 .. len)` range and the caller does not hold it yet, so without this
     * root a non-moving collector would sweep it (and a moving one relocate it)
     * mid-sift — a use-after-free read once the value is returned. The tracer
     * marks/forwards `pending` for the pointer-element kinds; it is 0 when idle. */
    int64_t pending;
} ZapHeap;

/* Three-way compare of two element words under the heap's ordering. Returns < 0
 * when `a` has higher priority than `b` (should sit closer to the root): for a
 * min-heap that is the smaller element, for a max-heap the larger.
 *
 * HEAP_ELEM_FN calls BACK into compiled Zap (`__cmp__`): `a`/`b` are struct
 * pointer words, read fresh from `h->data` by the caller and handed straight to
 * the comparator. A moving collector may run at that callback's safepoint, but
 * this routine holds no raw `h->data` base across it (the sift loops below
 * re-read `h->data` each access) and does not use `a`/`b` after the call, so it
 * is relocation-safe — the same discipline the comparator list sort (#2329) and
 * a struct-keyed dict use. */
static int64_t zap_heap_cmp(const ZapHeap *h, int64_t a, int64_t b) {
    int64_t c;
    if (h->kind == HEAP_ELEM_STR) {
        c = zap_str_cmp((void *)(intptr_t)a, (void *)(intptr_t)b);
    } else if (h->kind == HEAP_ELEM_F64) {
        /* Float elements are stored as reinterpreted words (#800); order them by
         * IEEE value under the NaN-greatest total order. */
        c = zap_f64_total_cmp(zap_f64_from_bits(a), zap_f64_from_bits(b));
    } else if (h->kind == HEAP_ELEM_FN) {
        c = ((ZapHeapCmpFn)h->cmpfn)((void *)(intptr_t)a, (void *)(intptr_t)b);
    } else {
        c = (a < b) ? -1 : (a > b ? 1 : 0);
    }
    return h->dir == HEAP_MAX ? (c < 0) - (c > 0) : c;
}

static void zap_heap_grow(ZapHeap *h) {
    int64_t cap = h->cap < 4 ? 4 : h->cap * 2;
    int64_t *data = (int64_t *)zap_ptrbuf((int64_t)cap * (int64_t)sizeof(int64_t));
    if (h->len > 0) {
        memcpy(data, h->data, (size_t)h->len * sizeof(int64_t));
    }
    h->data = data;
    h->cap = cap;
}

static void zap_heap_swap(ZapHeap *h, int64_t i, int64_t j) {
    int64_t t = h->data[i];
    h->data[i] = h->data[j];
    h->data[j] = t;
}

static void zap_heap_sift_up(ZapHeap *h, int64_t i) {
    while (i > 0) {
        int64_t parent = (i - 1) / 2;
        if (zap_heap_cmp(h, h->data[i], h->data[parent]) < 0) {
            zap_heap_swap(h, i, parent);
            i = parent;
        } else {
            break;
        }
    }
}

static void zap_heap_sift_down(ZapHeap *h, int64_t i) {
    for (;;) {
        int64_t l = 2 * i + 1;
        int64_t r = 2 * i + 2;
        int64_t top = i;
        if (l < h->len && zap_heap_cmp(h, h->data[l], h->data[top]) < 0) {
            top = l;
        }
        if (r < h->len && zap_heap_cmp(h, h->data[r], h->data[top]) < 0) {
            top = r;
        }
        if (top == i) {
            break;
        }
        zap_heap_swap(h, i, top);
        i = top;
    }
}

static void zap_heap_push_word(ZapHeap *h, int64_t word) {
    if (h->len == h->cap) {
        zap_heap_grow(h);
    }
    h->data[h->len] = word;
    int64_t index = h->len++;
    zap_heap_sift_up(h, index);
}

/* Remove and return the root word. The caller guarantees the heap is non-empty.
 * `top` is parked in `h->pending` across the sift so a collection triggered by a
 * HEAP_ELEM_FN `__cmp__` callback cannot sweep/relocate it (see ZapHeap). */
static int64_t zap_heap_pop_word(ZapHeap *h) {
    int64_t top = h->data[0];
    h->len--;
    if (h->len > 0) {
        h->pending = top;
        h->data[0] = h->data[h->len];
        zap_heap_sift_down(h, 0);
        top = h->pending;
        h->pending = 0;
    }
    return top;
}

/* pop/peek/replace on an empty heap raise a catchable `IndexError`, matching
 * out-of-range sequence indexing. pop/peek were made catchable in #1566;
 * `replace` joined them in #1579 (superseding the D-0236 abort). */
static void zap_heap_require_live(const ZapHeap *h, const char *op) {
    if (h->len == 0) {
        char buf[64];
        int n = snprintf(buf, sizeof(buf), "heap %s on an empty heap", op);
        if (n < 0) {
            n = 0;
        }
        if (n > (int)sizeof(buf) - 1) {
            n = (int)sizeof(buf) - 1;
        }
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(buf, (int64_t)n));
    }
}

void *zap_heap_new(int64_t kind, int64_t dir) {
    ZapHeap *h = (ZapHeap *)zap_obj(&zap_desc_heap);
    h->len = 0;
    h->cap = 0;
    h->data = NULL;
    h->kind = kind;
    h->dir = dir;
    h->cmpfn = NULL;
    h->pending = 0;
    return h;
}

/* An ordered-value-struct heap (zaplang-io/zap#2338): a HEAP_ELEM_FN heap whose
 * element pointer words order through `cmpfn` (the element `__cmp__`). The
 * comparator sort's discipline carries over — `cmpfn` is a static code pointer,
 * so storing it needs no GC care, and the sift loops re-read `h->data` after each
 * callback. */
void *zap_heap_new_cmp(int64_t dir, void *cmpfn) {
    ZapHeap *h = (ZapHeap *)zap_heap_new(HEAP_ELEM_FN, dir);
    h->cmpfn = cmpfn;
    return h;
}

int64_t zap_heap_len(void *h) { return ((ZapHeap *)h)->len; }

void zap_heap_push_i64(void *h, int64_t v) { zap_heap_push_word((ZapHeap *)h, v); }
void zap_heap_push_ptr(void *h, void *v) {
    zap_heap_push_word((ZapHeap *)h, (int64_t)(intptr_t)v);
}

int64_t zap_heap_pop_i64(void *hp) {
    ZapHeap *h = (ZapHeap *)hp;
    zap_heap_require_live(h, "pop");
    return zap_heap_pop_word(h);
}
void *zap_heap_pop_ptr(void *hp) {
    ZapHeap *h = (ZapHeap *)hp;
    zap_heap_require_live(h, "pop");
    return (void *)(intptr_t)zap_heap_pop_word(h);
}

int64_t zap_heap_peek_i64(void *hp) {
    ZapHeap *h = (ZapHeap *)hp;
    zap_heap_require_live(h, "peek");
    return h->data[0];
}
void *zap_heap_peek_ptr(void *hp) {
    ZapHeap *h = (ZapHeap *)hp;
    zap_heap_require_live(h, "peek");
    return (void *)(intptr_t)h->data[0];
}

/* `heap[float64]` (#800): the element word is a reinterpreted `double`, ordered
 * by `zap_f64_total_cmp` (NaN greatest). Storage and GC are identical to an
 * `i64` heap — only the comparator differs — so these wrap the word entry points
 * around the bit reinterpret. */
void zap_heap_push_f64(void *h, double v) {
    zap_heap_push_word((ZapHeap *)h, zap_f64_bits(v));
}
double zap_heap_pop_f64(void *hp) {
    ZapHeap *h = (ZapHeap *)hp;
    zap_heap_require_live(h, "pop");
    return zap_f64_from_bits(zap_heap_pop_word(h));
}
double zap_heap_peek_f64(void *hp) {
    ZapHeap *h = (ZapHeap *)hp;
    zap_heap_require_live(h, "peek");
    return zap_f64_from_bits(h->data[0]);
}

/* Snapshot the elements into a fresh list in priority (root-first) order,
 * leaving the live heap untouched: copy the backing array into a scratch heap
 * and drain it. */
static ZapHeap *zap_heap_clone(const ZapHeap *h, int64_t capacity) {
    ZapHeap *out = (ZapHeap *)zap_heap_new(h->kind, h->dir);
    out->cmpfn = h->cmpfn;
    if (capacity > 0) {
        out->data = (int64_t *)zap_ptrbuf(capacity * (int64_t)sizeof(int64_t));
        if (h->len > 0) {
            memcpy(out->data, h->data, (size_t)h->len * sizeof(int64_t));
        }
        out->len = h->len;
        out->cap = capacity;
    }
    return out;
}

void *zap_heap_copy(void *hp) {
    ZapHeap *h = (ZapHeap *)hp;
    return zap_heap_clone(h, h->len);
}

void zap_heap_clear(void *hp) {
    ZapHeap *h = (ZapHeap *)hp;
    h->data = NULL;
    h->len = 0;
    h->cap = 0;
}

void *zap_heap_items(void *hp) {
    ZapHeap *h = (ZapHeap *)hp;
    int64_t n = h->len;
    int64_t kind = h->kind;
    // Drain a scratch copy in priority order, recording the popped element words.
    // The scratch heap header is a C stack value and its backing buffer is malloc
    // memory — NOT a GC object: a HEAP_ELEM_FN `__cmp__` fired during the sift may
    // collect, and a GC-managed scratch held across that callback would be swept
    // (the precise collector roots only shadow-stack slots). `items` never mutates
    // `h`, so every element object stays reachable through the caller-rooted `h`
    // and the recorded pointer words remain valid; the result list is built only
    // after the callbacks finish, where no Zap code — and thus no collection —
    // runs while the C-local `out` is held.
    int64_t *ordered = NULL;
    if (n > 0) {
        ordered = (int64_t *)malloc((size_t)n * sizeof(int64_t));
        int64_t *scratch_data = (int64_t *)malloc((size_t)n * sizeof(int64_t));
        if (!ordered || !scratch_data) {
            free(ordered);
            free(scratch_data);
            const char *message = "heap snapshot is too large";
            zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(message, (int64_t)strlen(message)));
        }
        memcpy(scratch_data, h->data, (size_t)n * sizeof(int64_t));
        ZapHeap scratch;
        scratch.len = n;
        scratch.cap = n;
        scratch.data = scratch_data;
        scratch.kind = kind;
        scratch.dir = h->dir;
        scratch.cmpfn = h->cmpfn;
        scratch.pending = 0;
        for (int64_t k = 0; k < n; k++) {
            ordered[k] = zap_heap_pop_word(&scratch);
        }
        free(scratch_data);
    }
    ZapList *out = (ZapList *)zap_list_new();
    out->elem_ptr = kind == HEAP_ELEM_STR || kind == HEAP_ELEM_FN;
    for (int64_t k = 0; k < n; k++) {
        zap_list_push(out, ordered[k]);
    }
    free(ordered);
    return out;
}

static void zap_heap_heapify(ZapHeap *h) {
    for (int64_t i = h->len / 2; i > 0; i--) {
        zap_heap_sift_down(h, i - 1);
    }
}

void zap_heap_extend(void *hp, void *lp) {
    ZapHeap *h = (ZapHeap *)hp;
    ZapList *items = (ZapList *)lp;
    if (items->len == 0) {
        return;
    }
    if (items->len > INT64_MAX / (int64_t)sizeof(int64_t) - h->len) {
        const char *message = "heap is too large";
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(message, (int64_t)strlen(message)));
    }
    int64_t len = h->len + items->len;
    // Append and heapify IN PLACE on the caller-rooted `h`. A HEAP_ELEM_FN
    // `__cmp__` fired during heapify may collect, and the precise collector roots
    // only shadow-stack slots, so a separate scratch heap built here and held
    // across that callback would be swept. `h` is rooted by the compiled caller,
    // so its backing buffer and every element survive the collection; `items`
    // stays reachable through the caller too, and its words are copied in before
    // any callback runs. (A comparator that raises mid-heapify leaves `h` holding
    // the combined elements in an unspecified heap order — never a lost or
    // dangling element; it no longer defers the publish, which a GC-managed
    // scratch could not do safely.)
    while (h->cap < len) {
        zap_heap_grow(h);
    }
    memcpy(h->data + h->len, items->data, (size_t)items->len * sizeof(int64_t));
    h->len = len;
    zap_heap_heapify(h);
}

static void zap_heap_remove_at(ZapHeap *h, int64_t index) {
    h->len--;
    if (index == h->len) {
        return;
    }
    h->data[index] = h->data[h->len];
    if (index > 0 && zap_heap_cmp(h, h->data[index], h->data[(index - 1) / 2]) < 0) {
        zap_heap_sift_up(h, index);
    } else {
        zap_heap_sift_down(h, index);
    }
}

typedef int64_t (*ZapHeapEqFn)(void *, void *);

static int zap_heap_eq(const ZapHeap *h, int64_t a, int64_t b, ZapHeapEqFn eq) {
    switch (h->kind) {
    case HEAP_ELEM_STR:
        return zap_str_cmp((void *)(intptr_t)a, (void *)(intptr_t)b) == 0;
    case HEAP_ELEM_F64:
        return zap_f64_from_bits(a) == zap_f64_from_bits(b);
    case HEAP_ELEM_FN:
        return eq((void *)(intptr_t)a, (void *)(intptr_t)b) != 0;
    default:
        return a == b;
    }
}

static int64_t zap_heap_probe(ZapHeap *h, int64_t value, int64_t remove, ZapHeapEqFn eq) {
    for (int64_t i = 0; i < h->len; i++) {
        if (!zap_heap_eq(h, h->data[i], value, eq)) {
            continue;
        }
        if (remove) {
            // Remove in place on the caller-rooted `h`. `zap_heap_remove_at` sifts
            // (a HEAP_ELEM_FN `__cmp__` may collect), but every element stays
            // reachable through `h` and the sift re-reads `h->data`, so no GC care
            // beyond operating on the rooted heap is needed. (The earlier
            // copy-on-remove built a scratch heap that a mid-sift collection would
            // have swept, since the precise collector roots only shadow slots.)
            zap_heap_remove_at(h, i);
        }
        return 1;
    }
    if (remove) {
        const char *message = "heap.remove(x): x is not in heap";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(message, (int64_t)strlen(message)));
    }
    return 0;
}

int64_t zap_heap_probe_i64(void *h, int64_t value, int64_t remove) {
    return zap_heap_probe((ZapHeap *)h, value, remove, NULL);
}
int64_t zap_heap_probe_f64(void *h, double value, int64_t remove) {
    return zap_heap_probe((ZapHeap *)h, zap_f64_bits(value), remove, NULL);
}
int64_t zap_heap_probe_ptr(void *h, void *value, int64_t remove, void *eq) {
    return zap_heap_probe((ZapHeap *)h, (int64_t)(intptr_t)value, remove, (ZapHeapEqFn)eq);
}

/* ---------------------------------------------------------------------------
 * heap[T] ergonomics (ticket #978, D-0236): O(n) heapify, in-place
 * `heapreplace`/`heappushpop`, and top-/bottom-K (`nlargest`/`nsmallest`,
 * optionally keyed). These reuse the same binary-heap core as the base object
 * (sift up/down, the `dir`-flipped comparator) — no new ordering model. The
 * keyed top-K is *stable*: among elements whose keys tie, the one that came
 * earlier in the input wins (Python `heapq.nlargest`/`nsmallest` semantics),
 * achieved with a secondary original-index tiebreak that is NOT flipped by the
 * min/max direction. Keys are precomputed by the caller (lowering invokes the
 * `key=` closure per element and passes a parallel key list), so the runtime
 * calls back into Zap only when the projected key has a comparator.
 *
 * `n` is clamped to `[0, len]` (a negative or oversize count is not an error,
 * matching Python: `nlargest(-1, xs) == []`, `nlargest(len+5, xs)` is the whole
 * sequence sorted). `heapreplace` raises IndexError on an empty heap, like
 * `pop`; `heappushpop` is defined on the empty heap (it returns the pushed
 * value). ------------------------------------------------------------------ */

/* O(n) bottom-up heapify: build a heap directly from a list's element words
 * (Floyd's construction), rather than `n` sift-up pushes. `kind`/`dir` are as
 * `zap_heap_new`. The list stores 8-byte element words in exactly the heap's
 * representation (i64 value / `ZapStr` pointer bits / reinterpreted `double`),
 * so the words copy across verbatim; we then sift down every internal node from
 * the last parent back to the root. */
void *zap_heap_from_list(void *lp, int64_t kind, int64_t dir) {
    ZapList *xs = (ZapList *)lp;
    int64_t len = xs->len;
    ZapHeap *h = (ZapHeap *)zap_heap_new(kind, dir);
    if (len == 0) {
        return h;
    }
    while (h->cap < len) {
        zap_heap_grow(h);
    }
    memcpy(h->data, xs->data, (size_t)len * sizeof(int64_t));
    h->len = len;
    zap_heap_heapify(h);
    return h;
}

/* O(n) heapify of an ordered-value-struct list (zaplang-io/zap#2338): like
 * `zap_heap_from_list` but a HEAP_ELEM_FN heap ordered by `cmpfn` (the element
 * `__cmp__`). The sift-down calls back into compiled `__cmp__`, which may collect;
 * the precise collector roots only shadow-stack slots, so the freshly built heap
 * `h` — not yet returned, reachable from no root — would be swept if it were
 * heapified in place. Instead heapify a malloc scratch buffer (NOT a GC object):
 * every element stays reachable through the caller-rooted `xs`, and the GC heap is
 * built from the already-ordered words afterward, where no callback runs. */
void *zap_heap_from_list_cmp(void *lp, int64_t dir, void *cmpfn) {
    ZapList *xs = (ZapList *)lp;
    int64_t len = xs->len;
    if (len == 0) {
        return zap_heap_new_cmp(dir, cmpfn);
    }
    int64_t *scratch_data = (int64_t *)malloc((size_t)len * sizeof(int64_t));
    if (!scratch_data) {
        const char *message = "heap is too large";
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(message, (int64_t)strlen(message)));
    }
    memcpy(scratch_data, xs->data, (size_t)len * sizeof(int64_t));
    ZapHeap scratch;
    scratch.len = len;
    scratch.cap = len;
    scratch.data = scratch_data;
    scratch.kind = HEAP_ELEM_FN;
    scratch.dir = dir;
    scratch.cmpfn = cmpfn;
    scratch.pending = 0;
    zap_heap_heapify(&scratch);
    ZapHeap *h = (ZapHeap *)zap_heap_new_cmp(dir, cmpfn);
    while (h->cap < len) {
        zap_heap_grow(h);
    }
    memcpy(h->data, scratch_data, (size_t)len * sizeof(int64_t));
    h->len = len;
    free(scratch_data);
    return h;
}

/* heapreplace: pop the current root and push `x` in one step, returning the
 * popped (old) root. Because `x` is written straight into the root slot and
 * sifted down, the returned item may be SMALLER than `x` (that is the point of
 * heapreplace, and what distinguishes it from heappushpop). */
static int64_t zap_heap_replace_word(ZapHeap *h, int64_t x) {
    int64_t old = h->data[0];
    /* Root the extracted old root across the sift (pop-then-push): its slot is
     * overwritten by `x`, so without `pending` a HEAP_ELEM_FN `__cmp__`
     * collection would sweep/relocate it before it is returned (see ZapHeap). */
    h->pending = old;
    h->data[0] = x;
    zap_heap_sift_down(h, 0);
    old = h->pending;
    h->pending = 0;
    return old;
}

/* heappushpop: push `x`, then pop the root — returning the higher-priority of
 * `{x} ∪ heap`. If the heap is empty, or `x` already has priority over the root
 * (so `x` would be the new root), `x` is returned and the heap is UNCHANGED;
 * otherwise `x` displaces the root (which is returned) and sifts down. The
 * strict `cmp(root, x) < 0` test mirrors Python's `heap[0] < item`, so a tie
 * returns `x` and leaves the heap untouched. */
static int64_t zap_heap_pushpop_word(ZapHeap *h, int64_t x) {
    if (h->len == 0) {
        return x;
    }
    if (zap_heap_cmp(h, h->data[0], x) < 0) {
        int64_t old = h->data[0];
        /* Same transient-root discipline as replace: `old` leaves `data` before
         * the sift, so park it in `pending` across the callback (see ZapHeap).
         * (`x` is held rooted by the compiled caller for the whole call.) */
        h->pending = old;
        h->data[0] = x;
        zap_heap_sift_down(h, 0);
        old = h->pending;
        h->pending = 0;
        return old;
    }
    return x;
}

int64_t zap_heap_replace_i64(void *hp, int64_t x) {
    ZapHeap *h = (ZapHeap *)hp;
    zap_heap_require_live(h, "replace");
    return zap_heap_replace_word(h, x);
}
void *zap_heap_replace_ptr(void *hp, void *x) {
    ZapHeap *h = (ZapHeap *)hp;
    zap_heap_require_live(h, "replace");
    return (void *)(intptr_t)zap_heap_replace_word(h, (int64_t)(intptr_t)x);
}
double zap_heap_replace_f64(void *hp, double x) {
    ZapHeap *h = (ZapHeap *)hp;
    zap_heap_require_live(h, "replace");
    return zap_f64_from_bits(zap_heap_replace_word(h, zap_f64_bits(x)));
}

int64_t zap_heap_pushpop_i64(void *hp, int64_t x) {
    return zap_heap_pushpop_word((ZapHeap *)hp, x);
}
void *zap_heap_pushpop_ptr(void *hp, void *x) {
    return (void *)(intptr_t)zap_heap_pushpop_word((ZapHeap *)hp,
                                                    (int64_t)(intptr_t)x);
}
double zap_heap_pushpop_f64(void *hp, double x) {
    return zap_f64_from_bits(
        zap_heap_pushpop_word((ZapHeap *)hp, zap_f64_bits(x)));
}

/* Keep only indices in scratch storage. Key and element lists own the words
 * and their GC descriptors update pointers across comparator callbacks. */
static int64_t zap_heap_index_cmp(int64_t a, int64_t b, const ZapList *keys,
                                  const ZapHeap *order) {
    int64_t c = zap_heap_cmp(order, keys->data[a], keys->data[b]);
    return c != 0 ? c : (a > b) - (a < b);
}

static void zap_heap_index_sift_down(int64_t *indices, int64_t len, int64_t i,
                                     const ZapList *keys, const ZapHeap *order) {
    for (;;) {
        int64_t l = 2 * i + 1;
        int64_t r = 2 * i + 2;
        int64_t top = i;
        if (l < len && zap_heap_index_cmp(indices[l], indices[top], keys, order) < 0) {
            top = l;
        }
        if (r < len && zap_heap_index_cmp(indices[r], indices[top], keys, order) < 0) {
            top = r;
        }
        if (top == i) {
            break;
        }
        int64_t t = indices[i];
        indices[i] = indices[top];
        indices[top] = t;
        i = top;
    }
}

/* nlargest/nsmallest WITH a key: `elems` and `keys` are parallel lists (the
 * caller has already evaluated `key=` on each element). Order the (key, elem,
 * idx) triples by key under `dir`, stable on ties, pop `n` roots, and return a
 * list of the corresponding ELEMENTS (not keys) in priority order. `elem_kind`
 * tags the result list for GC. `n` is clamped to `[0, len]`. */
static void *zap_heap_topk_select(void *ep, void *kp, int64_t n,
                                  const ZapHeap *order, int64_t elem_kind) {
    ZapList *elems = (ZapList *)ep;
    ZapList *keys = (ZapList *)kp;
    int64_t len = elems->len < keys->len ? elems->len : keys->len;
    if (n < 0) {
        n = 0;
    }
    if (n > len) {
        n = len;
    }
    if (n == 0) {
        ZapList *empty = (ZapList *)zap_list_new();
        if (elem_kind == HEAP_ELEM_STR || elem_kind == HEAP_ELEM_FN) {
            empty->elem_ptr = 1;
        }
        return empty;
    }
    // Integer scratch in malloc memory, NOT GC buffers: a HEAP_ELEM_FN comparator
    // calls back into `__cmp__`, which may collect, and the precise collector
    // roots only shadow-stack slots, so a GC-managed scratch (or the result list)
    // held across that callback would be swept. Indices are plain integers, so
    // malloc memory holds them safely across the callbacks; `keys`/`elems` stay
    // reachable through the caller's shadow frame and are re-read each access. The
    // selected indices are gathered first; the result list is built only after the
    // comparator phase, where no Zap code — and thus no collection — runs.
    int64_t *indices = (int64_t *)malloc((size_t)len * sizeof(int64_t));
    int64_t *selected = (int64_t *)malloc((size_t)n * sizeof(int64_t));
    if (!indices || !selected) {
        free(indices);
        free(selected);
        const char *message = "heap selection is too large";
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(message, (int64_t)strlen(message)));
    }
    for (int64_t i = 0; i < len; i++) {
        indices[i] = i;
    }
    for (int64_t i = len / 2 - 1; i >= 0; i--) {
        zap_heap_index_sift_down(indices, len, i, keys, order);
    }
    int64_t heaplen = len;
    for (int64_t k = 0; k < n; k++) {
        selected[k] = indices[0];
        heaplen--;
        if (heaplen > 0) {
            indices[0] = indices[heaplen];
            zap_heap_index_sift_down(indices, heaplen, 0, keys, order);
        }
    }
    ZapList *out = (ZapList *)zap_list_new();
    if (elem_kind == HEAP_ELEM_STR || elem_kind == HEAP_ELEM_FN) {
        out->elem_ptr = 1;
    }
    for (int64_t k = 0; k < n; k++) {
        zap_list_push(out, elems->data[selected[k]]);
    }
    free(indices);
    free(selected);
    return out;
}

/* Top-K uses local ZapHeap values as ordering descriptors with no element storage.
 * Without a projection, the index tie-break also preserves order for distinct
 * objects with equal keys and for positive/negative zero. */
void *zap_heap_topk(void *lp, int64_t n, int64_t dir, int64_t kind) {
    ZapHeap order = {.kind = kind, .dir = dir};
    return zap_heap_topk_select(lp, lp, n, &order, kind);
}

void *zap_heap_topk_cmp(void *lp, int64_t n, int64_t dir, void *cmpfn) {
    ZapHeap order = {.kind = HEAP_ELEM_FN, .dir = dir, .cmpfn = cmpfn};
    return zap_heap_topk_select(lp, lp, n, &order, HEAP_ELEM_FN);
}

void *zap_heap_topk_keyed(void *ep, void *kp, int64_t n, int64_t dir,
                          int64_t key_kind, int64_t elem_kind) {
    ZapHeap order = {.kind = key_kind, .dir = dir};
    return zap_heap_topk_select(ep, kp, n, &order, elem_kind);
}

void *zap_heap_topk_keyed_cmp(void *ep, void *kp, int64_t n, int64_t dir,
                             void *cmpfn, int64_t elem_kind) {
    ZapHeap order = {.kind = HEAP_ELEM_FN, .dir = dir, .cmpfn = cmpfn};
    return zap_heap_topk_select(ep, kp, n, &order, elem_kind);
}
