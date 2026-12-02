/* FFI-8 (#548) end-to-end demonstrator — a SQLite-`sqlite3_mem_methods`-shaped
 * library with a settable allocator, proving per-library allocator hooks route a
 * C library's malloc/free/realloc/xSize to the accounted Zap passthrough
 * (docs/design/c-ffi.md §9 option 1). No real library is vendored: this shim
 * mimics the shape SQLite exposes via `sqlite3_config(SQLITE_CONFIG_MALLOC, &m)`.
 *
 * The allocator hooks are a TIER-2 vendored C adapter (SQLite uses `int` sizes +
 * an `xSize` hook, which the runtime canonical shims do not match), each
 * forwarding to a `zap_ffi_*` runtime primitive. The context is carried through
 * the library's conventional `pAppData` field — here the `void* ctx` the Zap side
 * passed via `ffi.allocator().opaque()`. */
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "zap_ffi_alloc.h"

/* The library's allocator-methods vtable (SQLite's `sqlite3_mem_methods`). */
typedef struct {
    void *(*xMalloc)(void *app, int n);
    void (*xFree)(void *app, void *p);
    void *(*xRealloc)(void *app, void *p, int n);
    int (*xSize)(void *app, void *p);
    void *pAppData; /* the allocator context token (our `ctx`) */
} mem_methods;

/* ---- the tier-2 adapter: SQLite-shape hooks forwarding to the runtime ------- */
static void *shim_malloc(void *app, int n) {
    return zap_ffi_alloc(app, (size_t)(n < 0 ? 0 : n));
}
static void shim_free(void *app, void *p) { zap_ffi_free(app, p); }
static void *shim_realloc(void *app, void *p, int n) {
    return zap_ffi_realloc(app, p, (size_t)(n < 0 ? 0 : n));
}
static int shim_size(void *app, void *p) {
    (void)app;
    return (int)zap_ffi_usable(p);
}

static mem_methods g_mem;

/* `zap_sqlite_install(ctx)` — register the adapter with the library, carrying the
 * Zap allocator context through `pAppData`. */
void zap_sqlite_install(void *ctx) {
    g_mem.xMalloc = shim_malloc;
    g_mem.xFree = shim_free;
    g_mem.xRealloc = shim_realloc;
    g_mem.xSize = shim_size;
    g_mem.pAppData = ctx;
}

/* A scripted allocate/fill/realloc/xSize/free workload exercising every hook, with
 * self-checks returning the first failing code (0 == all invariants held):
 *   1  a returned pointer was not 16-aligned (max_align_t contract)
 *   2  xSize did not report the requested size
 *   3  realloc did not preserve the existing contents
 *   4  realloc result was not 16-aligned
 *   5  calloc memory was not zeroed
 *   6  an allocation unexpectedly failed (no limit is set here)
 * The deterministic script: malloc sizes {1,3,7,13,16,100,1000}, one calloc of
 * 10*8, realloc the 100-byte block to 2000 (contents preserved), then free all. */
static const int SIZES[] = {1, 3, 7, 13, 16, 100, 1000};
#define NSIZES ((int)(sizeof(SIZES) / sizeof(SIZES[0])))

int zap_sqlite_exercise(void) {
    void *app = g_mem.pAppData;
    unsigned char *ptrs[NSIZES];

    for (int i = 0; i < NSIZES; i++) {
        int n = SIZES[i];
        unsigned char *p = (unsigned char *)g_mem.xMalloc(app, n);
        if (!p) {
            return 6;
        }
        if (((uintptr_t)p % 16) != 0) {
            return 1;
        }
        if (g_mem.xSize(app, p) != n) {
            return 2;
        }
        for (int j = 0; j < n; j++) {
            p[j] = (unsigned char)((i * 31 + j) & 0xff);
        }
        ptrs[i] = p;
    }

    /* calloc path (the zlib `zalloc` shape too): 10 * 8 bytes, must be zeroed. */
    unsigned char *z = (unsigned char *)zap_ffi_calloc(app, 10, 8);
    if (!z) {
        return 6;
    }
    if (((uintptr_t)z % 16) != 0) {
        return 1;
    }
    for (int j = 0; j < 80; j++) {
        if (z[j] != 0) {
            return 5;
        }
    }

    /* realloc the 100-byte block (index 5) to 2000 bytes; first 100 must survive. */
    int idx100 = 5;
    unsigned char *big = (unsigned char *)g_mem.xRealloc(app, ptrs[idx100], 2000);
    if (!big) {
        return 6;
    }
    if (((uintptr_t)big % 16) != 0) {
        return 4;
    }
    for (int j = 0; j < 100; j++) {
        if (big[j] != (unsigned char)((idx100 * 31 + j) & 0xff)) {
            return 3;
        }
    }
    if (g_mem.xSize(app, big) != 2000) {
        return 2;
    }
    ptrs[idx100] = big;

    /* free everything, incl. the calloc'd block, and a free(NULL) no-op. */
    for (int i = 0; i < NSIZES; i++) {
        g_mem.xFree(app, ptrs[i]);
    }
    g_mem.xFree(app, z);
    g_mem.xFree(app, NULL);
    return 0;
}
