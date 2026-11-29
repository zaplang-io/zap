/* zapany_test.c — unit test for the `Any` descriptor substrate (epic #1724,
 * issue #1726). Compiles `runtime/any.inc.c` standalone (plain `cc`, no LLVM, so
 * it runs on the laptop CI that cannot build the Immix codegen) and exercises:
 *   - the widened ZapTypeDesc carries type_id + name on the inline-scalar leaves,
 *     the none-descriptor, and the boxed-pair cell descriptor;
 *   - each leaf's `type_id` equals the FNV-1a name-hash convention (an
 *     independent recomputation here, so a fat-fingered literal cannot pass);
 *   - `zap_td_is_inline` classifies scalar/None as inline and every heap-shaped
 *     descriptor (and NULL) as non-inline;
 *   - pointer identity: each leaf is a distinct canonical global (so `desc`
 *     identity is type identity, as unbox #1727 relies on);
 *   - the two-word Any layout (ZAP_ANY_*_WORD) and the decision a tracer makes
 *     for an Any's `data` word — modelled here with a tiny mark-recording stub so
 *     the inline-vs-heap-pointer decision is asserted without the full collector.
 * Exits 0 on success.
 *
 *   cc crates/codegen/tests/zapany_test.c -o t && ./t */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* A minimal ZapTypeDesc matching zaprt.c's WIDENED layout (#1726): the four
 * original fields plus `type_id` + `name`. Kept in lockstep with the real struct
 * by hand (same discipline as zaparch_test.c's minimal ZapStr); if the real
 * struct's field order changes, this test must change with it. */
typedef struct ZapTypeDesc {
    int64_t size;
    int32_t kind;
    int32_t n_ptrs;
    const int32_t *ptr_offsets;
    uint64_t type_id;
    const char *name;
} ZapTypeDesc;

/* The ZAP_TD_* kind codes this fragment uses. Must match zaprt.c. */
enum {
    ZAP_TD_PRECISE = 0,
    ZAP_TD_ATOMIC = 1,
    ZAP_TD_LIST = 2,
    ZAP_TD_SCALAR = 14,
    ZAP_TD_NONE = 15,
    ZAP_TD_ANY = 16
};

/* A couple of heap-shaped descriptors to prove the predicate rejects non-leaves.
 * (The real build gets these from zaprt.c; the test defines its own so the
 * fragment compiles in isolation.) */
static const ZapTypeDesc zap_desc_list = {0, ZAP_TD_LIST, 0, NULL, 0, "list"};
static const ZapTypeDesc zap_desc_strobj = {0, ZAP_TD_ATOMIC, 0, NULL, 0, "str"};

#include "../src/runtime/any.inc.c"

static int zt_fail = 0;
#define CHECK(cond, msg)                                                                           \
    do {                                                                                           \
        if (!(cond)) {                                                                             \
            printf("FAIL: %s  (%s:%d)\n", (msg), __FILE__, __LINE__);                              \
            zt_fail++;                                                                             \
        }                                                                                          \
    } while (0)

/* Independent ground-truth recomputation of the type-id name-hash: 64-bit FNV-1a,
 * masked to 61 bits, +1024 — mirroring `custom_exception_type_id`
 * (crates/ir/src/lower.rs) and `zir::lower::type_name_hash`. No shared code with
 * the fragment's literals, so a mismatch catches a bad literal OR a drift from
 * the convention. */
static uint64_t ref_type_name_hash(const char *name) {
    uint64_t h = 0xcbf29ce484222325ULL;
    for (const char *p = name; *p; p++) {
        h ^= (uint64_t)(unsigned char)*p;
        h *= 0x100000001b3ULL;
    }
    return (h & 0x1fffffffffffffffULL) + 1024ULL;
}

/* Every inline-scalar leaf + the none-descriptor, with the name each should
 * carry. The boxed-pair cell `zap_desc_any` is checked separately (it is
 * heap-shaped, not inline). */
static const ZapTypeDesc *const INLINE_LEAVES[] = {
    &zap_desc_bool,  &zap_desc_char,    &zap_desc_int8,    &zap_desc_int16, &zap_desc_int32,
    &zap_desc_int64, &zap_desc_float32, &zap_desc_float64, &zap_desc_none,
};
static const char *const INLINE_NAMES[] = {
    "bool", "char", "int8", "int16", "int32", "int64", "float32", "float64", "None",
};
#define N_INLINE ((int)(sizeof(INLINE_LEAVES) / sizeof(INLINE_LEAVES[0])))

/* A tiny model of the tracer's decision for an Any's `data` word, independent of
 * the collector: given an Any value's descriptor, would the GC follow its `data`
 * word as a heap pointer? Exactly `!zap_td_is_inline`. */
static int would_trace_data(const ZapTypeDesc *vdesc) {
    return !zap_td_is_inline(vdesc);
}

int main(void) {
    /* 1. Each inline leaf: correct name, inline kind, type_id == the convention,
     *    non-zero, and its name hashes to its id. */
    for (int i = 0; i < N_INLINE; i++) {
        const ZapTypeDesc *d = INLINE_LEAVES[i];
        const char *nm = INLINE_NAMES[i];
        CHECK(d->name != NULL && strcmp(d->name, nm) == 0, nm);
        CHECK(zap_td_is_inline(d), "leaf must be inline");
        CHECK(d->kind == ZAP_TD_SCALAR || d->kind == ZAP_TD_NONE, "leaf kind");
        CHECK(d->type_id != 0, "leaf type_id populated");
        CHECK(d->type_id == ref_type_name_hash(nm), "leaf type_id == name-hash");
        CHECK(!would_trace_data(d), "Any data word for an inline leaf is NOT traced");
    }

    /* 2. None is distinct from the scalars and is the ZAP_TD_NONE kind. */
    CHECK(zap_desc_none.kind == ZAP_TD_NONE, "None kind");
    CHECK(zap_desc_int64.kind == ZAP_TD_SCALAR, "int64 is a scalar kind");

    /* 3. Pointer identity: every leaf is a distinct canonical global (desc
     *    identity == type identity, which unbox #1727 relies on). type_ids are
     *    likewise all distinct. */
    for (int i = 0; i < N_INLINE; i++) {
        for (int j = i + 1; j < N_INLINE; j++) {
            CHECK(INLINE_LEAVES[i] != INLINE_LEAVES[j], "distinct leaf identity");
            CHECK(INLINE_LEAVES[i]->type_id != INLINE_LEAVES[j]->type_id, "distinct type_id");
        }
    }

    /* 4. The boxed-pair cell descriptor: heap-shaped (NOT inline), ZAP_TD_ANY,
     *    sized two words, name "Any", id == the convention. The cell itself is a
     *    heap object the tracer walks; its inline-ness is about its OWN kind, and
     *    ZAP_TD_ANY is not an inline leaf. */
    CHECK(zap_desc_any.kind == ZAP_TD_ANY, "Any cell kind");
    CHECK(!zap_td_is_inline(&zap_desc_any), "Any cell descriptor is not an inline leaf");
    CHECK(zap_desc_any.size == (int64_t)(2 * sizeof(void *)), "Any cell is two words");
    CHECK(zap_desc_any.name && strcmp(zap_desc_any.name, "Any") == 0, "Any cell name");
    CHECK(zap_desc_any.type_id == ref_type_name_hash("Any"), "Any cell type_id");

    /* 5. The predicate rejects heap-shaped descriptors and NULL (so a heap-shaped
     *    Any payload — a str, a list, a user struct — IS traced, and a malformed
     *    NULL-desc Any is skipped rather than chased). */
    CHECK(!zap_td_is_inline(&zap_desc_list), "list is heap-shaped, not inline");
    CHECK(!zap_td_is_inline(&zap_desc_strobj), "str is heap-shaped, not inline");
    CHECK(!zap_td_is_inline(NULL), "NULL desc is not inline");
    CHECK(would_trace_data(&zap_desc_list), "Any holding a list traces its data word");
    CHECK(would_trace_data(&zap_desc_strobj), "Any holding a str traces its data word");

    /* 6. The two-word layout indices are the normative {desc, data} order. */
    CHECK(ZAP_ANY_DESC_WORD == 0, "desc is word 0");
    CHECK(ZAP_ANY_DATA_WORD == 1, "data is word 1");
    CHECK(ZAP_ANY_DESC_WORD != ZAP_ANY_DATA_WORD, "desc and data are distinct words");

    if (zt_fail == 0) {
        printf("zapany_test: all checks passed\n");
        return 0;
    }
    printf("zapany_test: %d check(s) FAILED\n", zt_fail);
    return 1;
}
