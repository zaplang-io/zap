/* FFI-11a (#2281) end-to-end demonstrator — the EXPERIMENTAL conservatively-
 * scanned C arena (docs/design/c-ffi.md §9 option 3 + Appendix A). A trusted leaf
 * library is handed a raw pointer to a Zap HEAP object (a pinned bytearray's data
 * buffer) and stashes it in a word of ARENA memory. With ZAP_FFI_ARENA_SCAN=1 the
 * precise Immix collector scans that arena word conservatively and pins the object
 * it points into, so the object survives a collection even though Zap holds no
 * other reference to it; under Boehm the scanned arena is backed by Boehm's own
 * scanned allocator, which keeps it live the same way. The library then re-reads
 * the stored pointer and re-checksums the bytes to prove the object survived
 * UNMOVED with its contents intact. */
#include <stddef.h>
#include <stdint.h>

#include "zap_ffi_arena.h"

static void *g_ctx;       /* the a.c_allocator().opaque() token */
static void **g_slot;     /* a word of SCANNED arena memory holding the Zap ptr */
static int64_t g_n;       /* byte length of the Zap buffer */
static uint64_t g_sum;    /* checksum of the bytes at store time */

void zap_scan_install(void *ctx) { g_ctx = ctx; }

/* Checksum the `n` bytes at the Zap heap pointer `p`, then stash `p` itself in a
 * freshly-allocated word of arena memory. Because the arena is scanned (and
 * non-moving), that word roots the Zap object and pins it. The pointer is live and
 * pinned for the rest of the enclosing `with arena` block. Returns 0 on success,
 * else 6 (arena slot allocation failed). */
int64_t zap_scan_store(void *p, int64_t n) {
    const unsigned char *b = (const unsigned char *)p;
    uint64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += b[i];
    }
    g_sum = s;
    g_n = n;
    g_slot = (void **)zap_ffi_arena_alloc(g_ctx, sizeof(void *));
    if (!g_slot) {
        return 6;
    }
    *g_slot = p; /* store the Zap heap pointer into scanned arena memory */
    return 0;
}

/* Re-read the Zap pointer from the scanned arena slot AFTER the Zap side dropped
 * its own reference and forced GC collections. A sound conservative scan pinned
 * the object in place, so the stored pointer is still valid and the bytes are
 * unchanged. Returns 0 on success, else: 7 (nothing stored), 2 (bytes
 * moved/corrupted/collected). */
int64_t zap_scan_verify(void) {
    if (!g_slot) {
        return 7;
    }
    const unsigned char *b = (const unsigned char *)(*g_slot);
    uint64_t s = 0;
    for (int64_t i = 0; i < g_n; i++) {
        s += b[i];
    }
    return (s == g_sum) ? 0 : 2;
}
