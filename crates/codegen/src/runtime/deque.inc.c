/* ---- deque: double-ended ring buffer of element words (#983) -------------
 * Generic over the element kind (i64 / pointer / float64). The ring stores raw
 * words; pointer-element deques are traced precisely by the ZAP_TD_DEQUE GC arm,
 * so the backing buffer is always allocated with `zap_ptrbuf` (conservatively
 * scanned under Boehm, a precisely-traced leaf under Immix) — identical to
 * `list`/`heap`. The `ZapDeque` struct and `DEQUE_ELEM_*` kinds are declared
 * near `ZapChan` above so the collector sees the layout. */
static const ZapTypeDesc zap_desc_deque = {(int64_t)sizeof(ZapDeque), ZAP_TD_DEQUE, 0, NULL};

void *zap_deque_new(int64_t kind) {
    ZapDeque *d = (ZapDeque *)zap_obj(&zap_desc_deque);
    d->maxlen = -1; /* unbounded; data/cap/head/len are zeroed by the allocator */
    d->kind = kind;
    return d;
}

/* Bounded deque with an exact non-negative capacity limit. */
void *zap_deque_bounded(int64_t maxlen, int64_t kind) {
    if (maxlen < 0) {
        const char message[] = "maxlen must be non-negative";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(message, sizeof(message) - 1));
    }
    ZapDeque *d = (ZapDeque *)zap_deque_new(kind);
    d->maxlen = maxlen;
    return d;
}

/* Grow a deque, re-linearizing the ring into a fresh doubled buffer
 * (head resets to 0). Bounded deques allocate on demand up to maxlen. */
static void zap_deque_grow(ZapDeque *d) {
    const int64_t max_slots = INT64_MAX / (int64_t)sizeof(int64_t);
    if (d->cap >= max_slots) {
        const char message[] = "deque capacity is too large";
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(message, sizeof(message) - 1));
    }
    int64_t cap = d->cap < 4 ? 4 : (d->cap <= max_slots / 2 ? d->cap * 2 : max_slots);
    if (d->maxlen >= 0 && cap > d->maxlen) cap = d->maxlen;
    int64_t *data = (int64_t *)zap_ptrbuf(cap * (int64_t)sizeof(int64_t));
    for (int64_t i = 0; i < d->len; i++) {
        data[i] = d->data[(d->head + i) % d->cap];
    }
    d->data = data;
    d->cap = cap;
    d->head = 0;
}

/* --- core ring ops over element words (kind-agnostic) --------------------- */
static void zap_deque_append_word(ZapDeque *d, int64_t v) {
    if (d->maxlen == 0) {
        return; /* a zero-bounded deque silently discards */
    }
    if (d->maxlen > 0 && d->len == d->maxlen) {
        d->head = (d->head + 1) % d->cap; /* full: drop the leftmost */
        d->len--;
    }
    if (d->len == d->cap) {
        zap_deque_grow(d);
    }
    d->data[(d->head + d->len) % d->cap] = v;
    d->len++;
}

static void zap_deque_appendleft_word(ZapDeque *d, int64_t v) {
    if (d->maxlen == 0) {
        return;
    }
    if (d->maxlen > 0 && d->len == d->maxlen) {
        d->len--; /* full: drop the rightmost */
    }
    if (d->len == d->cap) {
        zap_deque_grow(d);
    }
    d->head = (d->head - 1 + d->cap) % d->cap;
    d->data[d->head] = v;
    d->len++;
}

static int64_t zap_deque_pop_word(ZapDeque *d) {
    if (d->len == 0) {
        const char *m = "pop from an empty deque";
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int64_t slot = (d->head + d->len - 1) % d->cap;
    int64_t v = d->data[slot];
    d->data[slot] = 0;
    d->len--;
    return v;
}

static int64_t zap_deque_popleft_word(ZapDeque *d) {
    if (d->len == 0) {
        const char *m = "pop from an empty deque";
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int64_t v = d->data[d->head];
    d->data[d->head] = 0;
    d->head = (d->head + 1) % d->cap;
    d->len--;
    return v;
}

static int64_t zap_deque_get_word(ZapDeque *d, int64_t i) {
    if (i < 0) i += d->len;
    if (i < 0 || i >= d->len) {
        char buf[96];
        int n = snprintf(buf, sizeof(buf), "deque index %lld out of range (len %lld)",
                         (long long)i, (long long)d->len);
        if (n < 0) {
            n = 0;
        }
        if (n > (int)sizeof(buf) - 1) {
            n = (int)sizeof(buf) - 1;
        }
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(buf, (int64_t)n));
    }
    return d->data[(d->head + i) % d->cap];
}

/* --- kind-typed entry points --------------------------------------------- */
static void zap_deque_insert_word(ZapDeque *d, int64_t i, int64_t word) {
    if (d->maxlen >= 0 && d->len == d->maxlen) {
        const char msg[] = "deque already at its maximum size";
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(msg, sizeof(msg) - 1));
    }
    if (i < 0) {
        i += d->len;
        if (i < 0) i = 0;
    }
    if (i > d->len) i = d->len;
    if (d->len == d->cap) zap_deque_grow(d);
    for (int64_t j = d->len; j > i; --j) {
        d->data[(d->head + j) % d->cap] = d->data[(d->head + j - 1) % d->cap];
    }
    d->data[(d->head + i) % d->cap] = word;
    ++d->len;
}

void zap_deque_insert_i64(void *d, int64_t i, int64_t v) {
    zap_deque_insert_word(d, i, v);
}

void zap_deque_insert_ptr(void *d, int64_t i, void *v) {
    zap_deque_insert_word(d, i, (int64_t)(intptr_t)v);
}

void zap_deque_insert_f64(void *d, int64_t i, double v) {
    zap_deque_insert_word(d, i, zap_f64_bits(v));
}

void zap_deque_append_i64(void *dp, int64_t v) { zap_deque_append_word((ZapDeque *)dp, v); }
void zap_deque_append_ptr(void *dp, void *v) {
    zap_deque_append_word((ZapDeque *)dp, (int64_t)(intptr_t)v);
}
void zap_deque_append_f64(void *dp, double v) {
    zap_deque_append_word((ZapDeque *)dp, zap_f64_bits(v));
}
void zap_deque_appendleft_i64(void *dp, int64_t v) { zap_deque_appendleft_word((ZapDeque *)dp, v); }
void zap_deque_appendleft_ptr(void *dp, void *v) {
    zap_deque_appendleft_word((ZapDeque *)dp, (int64_t)(intptr_t)v);
}
void zap_deque_appendleft_f64(void *dp, double v) {
    zap_deque_appendleft_word((ZapDeque *)dp, zap_f64_bits(v));
}

int64_t zap_deque_pop_i64(void *dp) { return zap_deque_pop_word((ZapDeque *)dp); }
void *zap_deque_pop_ptr(void *dp) { return (void *)(intptr_t)zap_deque_pop_word((ZapDeque *)dp); }
double zap_deque_pop_f64(void *dp) { return zap_f64_from_bits(zap_deque_pop_word((ZapDeque *)dp)); }
int64_t zap_deque_popleft_i64(void *dp) { return zap_deque_popleft_word((ZapDeque *)dp); }
void *zap_deque_popleft_ptr(void *dp) {
    return (void *)(intptr_t)zap_deque_popleft_word((ZapDeque *)dp);
}
double zap_deque_popleft_f64(void *dp) {
    return zap_f64_from_bits(zap_deque_popleft_word((ZapDeque *)dp));
}

int64_t zap_deque_len(void *dp) { return ((ZapDeque *)dp)->len; }
int64_t zap_deque_maxlen(void *dp) { return ((ZapDeque *)dp)->maxlen; }

/* Index from the left (0 == leftmost). */
int64_t zap_deque_get_i64(void *dp, int64_t i) { return zap_deque_get_word((ZapDeque *)dp, i); }
void *zap_deque_get_ptr(void *dp, int64_t i) {
    return (void *)(intptr_t)zap_deque_get_word((ZapDeque *)dp, i);
}
double zap_deque_get_f64(void *dp, int64_t i) {
    return zap_f64_from_bits(zap_deque_get_word((ZapDeque *)dp, i));
}

void zap_deque_clear(void *dp) {
    ZapDeque *d = (ZapDeque *)dp;
    for (int64_t i = 0; i < d->len; ++i) {
        d->data[(d->head + i) % d->cap] = 0;
    }
    d->head = 0;
    d->len = 0;
}

/* Snapshot the elements left-to-right into a fresh `list[elem]` for `for x in d`
 * (model on zap_set_items / zap_heap_items). */
void *zap_deque_items(void *dp) {
    ZapDeque *d = (ZapDeque *)dp;
    void *out = zap_list_new();
    for (int64_t i = 0; i < d->len; i++) {
        int64_t w = d->data[(d->head + i) % d->cap];
        if (d->kind == DEQUE_ELEM_PTR) {
            zap_list_push_ptr(out, (void *)(intptr_t)w);
        } else if (d->kind == DEQUE_ELEM_F64) {
            zap_list_push_f64(out, zap_f64_from_bits(w));
        } else {
            zap_list_push_i64(out, w);
        }
    }
    return out;
}


static int64_t zap_deque_checked_index(ZapDeque *d, int64_t index) {
    if (index < 0) index += d->len;
    if (index < 0 || index >= d->len) {
        const char message[] = "deque index out of range";
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(message, sizeof(message) - 1));
    }
    return index;
}

static void zap_deque_set_word(ZapDeque *d, int64_t index, int64_t word) {
    index = zap_deque_checked_index(d, index);
    d->data[(d->head + index) % d->cap] = word;
}

void zap_deque_set_i64(void *d, int64_t i, int64_t v) {
    zap_deque_set_word(d, i, v);
}
void zap_deque_set_f64(void *d, int64_t i, double v) {
    zap_deque_set_word(d, i, zap_f64_bits(v));
}
void zap_deque_set_ptr(void *d, int64_t i, void *v) {
    zap_deque_set_word(d, i, (int64_t)(intptr_t)v);
}

void zap_deque_del(void *dp, int64_t index) {
    ZapDeque *d = dp;
    index = zap_deque_checked_index(d, index);
    if (index < d->len / 2) {
        for (int64_t i = index; i > 0; --i) {
            d->data[(d->head + i) % d->cap] = d->data[(d->head + i - 1) % d->cap];
        }
        zap_deque_popleft_word(d);
    } else {
        for (int64_t i = index; i + 1 < d->len; ++i) {
            d->data[(d->head + i) % d->cap] = d->data[(d->head + i + 1) % d->cap];
        }
        zap_deque_pop_word(d);
    }
}

void zap_deque_reverse(void *dp) {
    ZapDeque *d = dp;
    for (int64_t i = 0; i < d->len / 2; ++i) {
        int64_t left = (d->head + i) % d->cap;
        int64_t right = (d->head + d->len - i - 1) % d->cap;
        int64_t word = d->data[left];
        d->data[left] = d->data[right];
        d->data[right] = word;
    }
}

void zap_deque_rotate(void *dp, int64_t places) {
    ZapDeque *d = dp;
    if (d->len <= 1) return;
    places %= d->len;
    if (places > d->len / 2) places -= d->len;
    if (places < -d->len / 2) places += d->len;
    while (places > 0) {
        zap_deque_appendleft_word(d, zap_deque_pop_word(d));
        --places;
    }
    while (places < 0) {
        zap_deque_append_word(d, zap_deque_popleft_word(d));
        ++places;
    }
}

static ZapDeque *zap_deque_empty_like(ZapDeque *d) {
    ZapDeque *out = zap_deque_new(d->kind);
    out->maxlen = d->maxlen;
    return out;
}

static void zap_deque_append_ring(ZapDeque *dst, const ZapDeque *src) {
    for (int64_t i = 0; i < src->len; ++i) {
        zap_deque_append_word(dst, src->data[(src->head + i) % src->cap]);
    }
}

void *zap_deque_copy(void *dp) {
    ZapDeque *d = dp;
    ZapDeque *copy = zap_deque_empty_like(d);
    zap_deque_append_ring(copy, d);
    return copy;
}

void *zap_deque_concat(void *lhs, void *rhs) {
    ZapDeque *copy = zap_deque_copy(lhs);
    zap_deque_append_ring(copy, rhs);
    return copy;
}

void *zap_deque_repeat(void *dp, int64_t count) {
    ZapDeque *d = dp;
    ZapDeque *out = zap_deque_empty_like(d);
    if (d->len == 0 || count <= 0) return out;
    if (d->maxlen >= 0) {
        /* Only the last `maxlen` items survive: ceil(maxlen / len) copies of a
         * period-`len` sequence leave exactly the same tail as any more. */
        int64_t whole = d->maxlen / d->len + (d->maxlen % d->len != 0);
        if (count > whole) count = whole;
    }
    /* A huge bound (or none) cannot cap the work: refuse a result that could
     * never be allocated instead of looping until the allocator gives up. */
    if (count > (INT64_MAX / (int64_t)sizeof(int64_t)) / d->len) {
        const char message[] = "repeated deque is too large";
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(message, sizeof(message) - 1));
    }
    for (int64_t i = 0; i < count; ++i) {
        zap_deque_append_ring(out, d);
    }
    return out;
}

/* `q *= n` (#1753): repeat IN PLACE, as CPython's `deque.__imul__` does, so
 * every alias of `q` sees the result. Builds the repetition (same bound and
 * MemoryError guard as `*`) and then adopts its ring. */
void zap_deque_imul(void *dp, int64_t count) {
    ZapDeque *d = dp;
    ZapDeque *out = zap_deque_repeat(d, count);
    d->data = out->data;
    d->cap = out->cap;
    d->head = out->head;
    d->len = out->len;
}
