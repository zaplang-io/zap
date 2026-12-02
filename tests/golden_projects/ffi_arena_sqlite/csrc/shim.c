/* FFI-11 (#551) end-to-end demonstrator — a SQLite-`sqlite3_mem_methods`-shaped
 * library whose allocations are routed into a Zap ARENA (docs/design/c-ffi.md §9
 * option 3 + Appendix A). SQLite's methods are int-sized: `void *(*xMalloc)(int)`,
 * `void (*xFree)(void*)`, `void *(*xRealloc)(void*,int)`, `int (*xSize)(void*)`,
 * plus a `pAppData` context pointer. A tier-2 adapter forwards them to the
 * arena-backed runtime primitives (the `pAppData` is the token from
 * `a.c_allocator().opaque()`), so the library's allocations land in the arena's
 * non-moving, bulk-freed region. This is the richer proof: realloc
 * content-preservation + `xSize`, free-no-op, and the `cap` -> NULL OOM path. */
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "zap_ffi_arena.h"

typedef struct {
    void *(*xMalloc)(void *app, int n);
    void (*xFree)(void *app, void *p);
    void *(*xRealloc)(void *app, void *p, int n);
    int (*xSize)(void *app, void *p);
    void *pAppData;
} mem_methods;

static void *shim_malloc(void *app, int n) {
    return zap_ffi_arena_alloc(app, (size_t)(n < 0 ? 0 : n));
}
static void shim_free(void *app, void *p) { zap_ffi_arena_free(app, p); }
static void *shim_realloc(void *app, void *p, int n) {
    return zap_ffi_arena_realloc(app, p, (size_t)(n < 0 ? 0 : n));
}
static int shim_size(void *app, void *p) {
    (void)app;
    return (int)zap_ffi_arena_usable(p);
}

static mem_methods g_mm;

void zap_sqlite_install(void *ctx) {
    g_mm.xMalloc = shim_malloc;
    g_mm.xFree = shim_free;
    g_mm.xRealloc = shim_realloc;
    g_mm.xSize = shim_size;
    g_mm.pAppData = ctx;
}

/* Scripted alloc/realloc(grow)/realloc(shrink)/free/cap-OOM sequence with data
 * written and read back. Returns 0 on success, else a distinct failure code. */
int zap_sqlite_exercise(void) {
    void *app = g_mm.pAppData;

    /* xMalloc(40): 16-aligned, writable; xSize reports the request. */
    unsigned char *p = (unsigned char *)g_mm.xMalloc(app, 40);
    if (!p) {
        return 6; /* allocation failed */
    }
    if (((uintptr_t)p % 16) != 0) {
        return 1; /* not 16-aligned */
    }
    if (g_mm.xSize(app, p) != 40) {
        return 3; /* xSize mismatch */
    }
    for (int j = 0; j < 40; j++) {
        p[j] = (unsigned char)(j + 1);
    }

    /* xRealloc GROW 40 -> 100: first 40 bytes preserved, new size reported. */
    unsigned char *q = (unsigned char *)g_mm.xRealloc(app, p, 100);
    if (!q) {
        return 7; /* realloc-grow failed */
    }
    if (((uintptr_t)q % 16) != 0) {
        return 1;
    }
    if (g_mm.xSize(app, q) != 100) {
        return 3;
    }
    for (int j = 0; j < 40; j++) {
        if (q[j] != (unsigned char)(j + 1)) {
            return 4; /* contents not preserved across realloc */
        }
    }

    /* xRealloc SHRINK 100 -> 24: in place, size reported; bytes still readable. */
    unsigned char *r = (unsigned char *)g_mm.xRealloc(app, q, 24);
    if (!r) {
        return 8; /* realloc-shrink failed */
    }
    if (g_mm.xSize(app, r) != 24) {
        return 3;
    }
    for (int j = 0; j < 24; j++) {
        if (r[j] != (unsigned char)(j + 1)) {
            return 4;
        }
    }

    /* xFree is a no-op (bulk-freed at arena close); the bytes remain readable. */
    g_mm.xFree(app, r);
    if (r[0] != (unsigned char)1) {
        return 9; /* a no-op free must not have scrubbed the block */
    }

    /* cap -> NULL: a request past the arena's `cap` returns NULL (the library's
     * documented OOM path) and must NOT raise across the C boundary. */
    void *huge = g_mm.xMalloc(app, 1 << 20);
    if (huge != NULL) {
        return 10; /* cap not enforced */
    }

    return 0;
}
