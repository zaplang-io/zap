/* any.inc.c — the `Any` type's descriptor substrate (epic #1724, issue #1726).
 *
 * `Any` is a two-word value `{ const ZapTypeDesc* desc, void* data }` — the
 * interface fat pointer (D-0016) with the `itable` slot repurposed as a type
 * descriptor. Representation is TAGGED-INLINE (ADR locked #2): a word-size scalar
 * (`bool`/`char`/`int8/16/32/64`/`float32/64`) is stored INLINE in `data` with no
 * allocation; every other (heap-shaped) payload keeps a heap pointer in `data`;
 * `None` is a distinct none-descriptor. The descriptor tells the GC tracer and
 * the unbox path (#1727) which of the two a given `Any` slot is.
 *
 * This fragment defines the finite, canonical set of leaf descriptors plus the
 * inline predicate. It is collector-agnostic (compiles under both the Boehm and
 * the precise Immix builds) and is `#include`d by `zaprt.c` after `ZapTypeDesc`,
 * the `ZAP_TD_*` kinds, and the container descriptors are in scope. The
 * precise-collector tracing of an `Any` slot lives in `runtime/gc.inc.c`, which
 * consults `zap_td_is_inline` defined here.
 *
 * It is also compiled standalone by `crates/codegen/tests/zapany_test.c` (plain
 * `cc`, no LLVM), which supplies a matching minimal `ZapTypeDesc` + kinds and
 * asserts the descriptor contents, the predicate, pointer-identity, and that each
 * `type_id` equals the FNV-1a name-hash convention (so the host test is the gate
 * the LLVM-less laptop CI can run).
 *
 * `type_id` is the stable name-hash, computed EXACTLY like a custom exception's
 * type-id (`crates/ir/src/lower.rs` `custom_exception_type_id`: 64-bit FNV-1a
 * over the name bytes, masked to 61 bits, then +1024). Keep the literals below in
 * sync with that formula — the standalone test recomputes and asserts each one.
 * Within a whole-program AOT binary, pointer identity of the descriptor IS type
 * identity; `type_id` is carried for a future cross-TU / dynamic-loading need and
 * is NOT consumed by v1 dispatch. */

/* Physical layout of a two-word `Any` value / boxed pair cell, as word indices.
 * The ADR's normative form is `{ const ZapTypeDesc* desc, void* data }` (the
 * descriptor word first, then the data word). #1725's codegen emits `Any` values
 * and the boxed cell in this order; the GC tracer (`runtime/gc.inc.c`) and the
 * unbox path (#1727) read the two words through these indices, so the order has a
 * SINGLE source of truth here — flipping these two re-orders every consumer. */
#define ZAP_ANY_DESC_WORD 0
#define ZAP_ANY_DATA_WORD 1

/* The inline-scalar leaves. `size` is the scalar's natural width (informational —
 * an inline scalar is never heap-allocated through its descriptor); `kind` is
 * ZAP_TD_SCALAR so the tracer skips the `data` word. Each is a single canonical
 * global so its address is a stable per-type identity. */
const ZapTypeDesc zap_desc_bool = {1, ZAP_TD_SCALAR, 0, NULL, 0x0d2fd49bc6b018bdULL, "bool"};
const ZapTypeDesc zap_desc_char = {4, ZAP_TD_SCALAR, 0, NULL, 0x12a393910b5b42bdULL, "char"};
const ZapTypeDesc zap_desc_int8 = {1, ZAP_TD_SCALAR, 0, NULL, 0x15a67dc57a8fe632ULL, "int8"};
const ZapTypeDesc zap_desc_int16 = {2, ZAP_TD_SCALAR, 0, NULL, 0x19e84c8f42970671ULL, "int16"};
const ZapTypeDesc zap_desc_int32 = {4, ZAP_TD_SCALAR, 0, NULL, 0x19e1c08f4291acdfULL, "int32"};
const ZapTypeDesc zap_desc_int64 = {8, ZAP_TD_SCALAR, 0, NULL, 0x19d0c88f42834744ULL, "int64"};
const ZapTypeDesc zap_desc_float32 =
    {4, ZAP_TD_SCALAR, 0, NULL, 0x0d029aa3885d5e30ULL, "float32"};
const ZapTypeDesc zap_desc_float64 =
    {8, ZAP_TD_SCALAR, 0, NULL, 0x0cf8aea388552ba7ULL, "float64"};

/* The `None` leaf: an `Any` bearing it spans "no value". Its `data` word carries
 * no heap pointer (the tracer skips it). `size` 0 — None has no payload. */
const ZapTypeDesc zap_desc_none = {0, ZAP_TD_NONE, 0, NULL, 0x069b18c6d2d9cd5bULL, "None"};

/* A boxed `Any` pair cell `{ const ZapTypeDesc* desc, void* data }` as its own
 * heap object (a uniform collection element word points at one — the `list[Any]`
 * case #1725 emits). `size` is the two pointer words; its `desc` word is a static
 * global the precise tracer skips, and its `data` word is traced only when its
 * own `desc` is heap-shaped (the `ZAP_TD_ANY` case in `gc.inc.c`). n_ptrs/offsets
 * stay 0/NULL: the conditional two-word walk is special-cased by kind, not driven
 * by the generic PRECISE offset list. */
const ZapTypeDesc zap_desc_any =
    {(int64_t)(2 * sizeof(void *)), ZAP_TD_ANY, 0, NULL, 0x1999d4199ff4582dULL, "Any"};

/* True when an `Any` bearing descriptor `d` stores its value INLINE in the `data`
 * word (a scalar leaf or `None`), so `data` is NOT a heap pointer and the GC must
 * skip it. False for every heap-shaped payload (a str, a user struct, a list, …)
 * whose `data` word is a genuine heap pointer to trace and relocate. A NULL `d`
 * is treated as non-inline (defensive: a malformed `Any` is never silently
 * dropped by the tracer). Defined `static inline` so it costs nothing and raises
 * no unused-function warning in the Boehm build, where only the forward
 * declaration in `zaprt.c` and this definition exist. */
static inline int zap_td_is_inline(const ZapTypeDesc *d) {
    return d != NULL && (d->kind == ZAP_TD_SCALAR || d->kind == ZAP_TD_NONE);
}
