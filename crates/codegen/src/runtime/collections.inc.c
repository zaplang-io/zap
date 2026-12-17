/* zap runtime fragment: collections.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * stdlib: collections extras — deque / oset (ticket #102, D-0056)
 * ---------------------------------------------------------------------------
 * These build on the existing collection machinery (#21/#38). Elements are i64
 * words (ptr/str element kinds deferred to a follow-up). The module surface is
 * the opaque-handle pattern (like crypto #105): a `_new` returns a GC handle,
 * free functions operate on it; sema types the handle as `bytes` and lowering
 * passes it as a pointer.
 *
 * deque: a double-ended ring buffer with O(1) push/pop at both ends and an
 *   optional bounded `maxlen` (Python collections.deque). The header is a
 *   PRECISE GC object whose single traced field is a pointer-free i64 leaf
 *   buffer (zap_buf) — so the precise collector keeps the buffer alive
 *   generically via `ptr_offsets`, with no zapgc.inc.c change.
 * oset (insertion-ordered set): composed from an existing list (insertion
 *   order) + set (O(1) membership); a PRECISE 2-pointer header. Both pointees
 *   are ordinary GC objects that trace themselves.
 *
 * Out-of-range access / pop-from-empty aborts, matching list's no-exception-
 * runtime convention (ticket #22).
 * ========================================================================== */

/* ---- oset: insertion-ordered set = list (order) + set (membership) -------
 * Generic over any `Hashable` element (#983, #2506): an i64 word, a string
 * pointer (`str` / `bytes`, hashed by content), a float (canonicalized and
 * NaN-rejected like a `set[float64]` member, D-0138), or a struct / tuple /
 * `Optional` element hashed through its `__hash__` / `__eq__` function
 * pointers (the `set` struct-key path, `zap_set_add_fn`). `kind` selects the
 * backing set/list entry points; the backing containers set their own
 * `elem_ptr` and so are GC-traced correctly for pointer elements, so `ZapOset`
 * itself stays a plain PRECISE two-pointer struct (no new GC arm — the
 * `order`/`member` sub-containers trace elements). */
enum { OSET_ELEM_I64 = 0, OSET_ELEM_PTR = 1, OSET_ELEM_FN = 2, OSET_ELEM_F64 = 3 };
typedef struct {
    void *order;   /* ZapList* — elements in insertion order */
    void *member;  /* ZapSet*  — O(1) membership test        */
    int64_t kind;  /* OSET_ELEM_*                              */
} ZapOset;

static const int32_t zap_off_oset[] = {(int32_t)offsetof(ZapOset, order),
                                       (int32_t)offsetof(ZapOset, member)};
static const ZapTypeDesc zap_desc_oset = {(int64_t)sizeof(ZapOset), ZAP_TD_PRECISE, 2,
                                          zap_off_oset};

void *zap_oset_new(int64_t kind) {
    ZapOset *s = (ZapOset *)zap_obj(&zap_desc_oset);
    s->kind = kind;
    /* order/member are NULL until set; the allocator zeroed them, so a GC
     * triggered inside zap_list_new()/zap_set_new() traces NULL safely. */
    s->order = zap_list_new();
    s->member = zap_set_new();
    return s;
}

static int64_t zap_oset_contains_word(ZapOset *s, int64_t v) {
    if (s->kind == OSET_ELEM_PTR) {
        return zap_set_contains_str(s->member, (void *)(intptr_t)v);
    }
    return zap_set_contains_i64(s->member, v);
}

static void zap_oset_add_word(ZapOset *s, int64_t v) {
    if (zap_oset_contains_word(s, v)) {
        return;
    }
    if (s->kind == OSET_ELEM_PTR) {
        zap_set_add_str(s->member, (void *)(intptr_t)v);
        zap_list_push_ptr(s->order, (void *)(intptr_t)v);
    } else {
        zap_set_add_i64(s->member, v);
        zap_list_push_i64(s->order, v);
    }
}

void zap_oset_add_i64(void *sp, int64_t v) { zap_oset_add_word((ZapOset *)sp, v); }
void zap_oset_add_ptr(void *sp, void *v) {
    zap_oset_add_word((ZapOset *)sp, (int64_t)(intptr_t)v);
}

int64_t zap_oset_contains_i64(void *sp, int64_t v) {
    return zap_oset_contains_word((ZapOset *)sp, v);
}
int64_t zap_oset_contains_ptr(void *sp, void *v) {
    return zap_oset_contains_word((ZapOset *)sp, (int64_t)(intptr_t)v);
}

/* A struct / tuple / `Optional` element (#2506): membership hashes and
 * compares through the element type's `__hash__` / `__eq__`, which may call
 * back into user code (and may raise, or run a collection), so `s` is
 * re-read through `sp` after the probe rather than cached across it. */
void zap_oset_add_fn(void *sp, void *v, void *hashfn, void *eqfn) {
    if (zap_set_contains_fn(((ZapOset *)sp)->member, v, hashfn, eqfn)) {
        return;
    }
    zap_set_add_fn(((ZapOset *)sp)->member, v, hashfn, eqfn);
    zap_list_push_ptr(((ZapOset *)sp)->order, v);
}
int64_t zap_oset_contains_fn(void *sp, void *v, void *hashfn, void *eqfn) {
    return zap_set_contains_fn(((ZapOset *)sp)->member, v, hashfn, eqfn);
}

/* A float element (#2506): the backing set canonicalizes `-0.0` and raises
 * `ValueError` on NaN (D-0138), exactly as `set[float64]` does. */
void zap_oset_add_f64(void *sp, double v) {
    ZapOset *s = (ZapOset *)sp;
    if (zap_set_contains_f64(s->member, v)) {
        return;
    }
    zap_set_add_f64(s->member, v);
    zap_list_push_f64(s->order, v);
}
int64_t zap_oset_contains_f64(void *sp, double v) {
    return zap_set_contains_f64(((ZapOset *)sp)->member, v);
}

int64_t zap_oset_len(void *sp) { return zap_list_len(((ZapOset *)sp)->order); }

int64_t zap_oset_get_i64(void *sp, int64_t i) {
    return zap_list_get_i64(((ZapOset *)sp)->order, i);
}
void *zap_oset_get_ptr(void *sp, int64_t i) {
    return zap_list_get_ptr(((ZapOset *)sp)->order, i);
}
double zap_oset_get_f64(void *sp, int64_t i) {
    return zap_list_get_f64(((ZapOset *)sp)->order, i);
}

/* Snapshot the elements in insertion order into a fresh `list[elem]` for
 * `for x in s` (model on zap_set_items). */
void *zap_oset_items(void *sp) {
    ZapOset *s = (ZapOset *)sp;
    int64_t n = zap_list_len(s->order);
    void *out = zap_list_new();
    for (int64_t i = 0; i < n; i++) {
        if (s->kind == OSET_ELEM_PTR || s->kind == OSET_ELEM_FN) {
            zap_list_push_ptr(out, zap_list_get_ptr(s->order, i));
        } else if (s->kind == OSET_ELEM_F64) {
            zap_list_push_f64(out, zap_list_get_f64(s->order, i));
        } else {
            zap_list_push_i64(out, zap_list_get_i64(s->order, i));
        }
    }
    return out;
}

