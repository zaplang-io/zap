/* FFI-8 (#548) end-to-end demonstrator — the soft-limit OOM path. When an
 * allocator's `Allocator.set_limit(n)` cap would be exceeded, the registered hook
 * returns NULL (the C library's documented out-of-memory path); nothing raises
 * across the C boundary, and the C library handles NULL on its own terms
 * (docs/design/c-ffi.md §9 option 1). This shim stores the allocator context and
 * exposes a single-allocation probe the Zap side drives. */
#include <stddef.h>
#include <stdint.h>

#include "zap_ffi_alloc.h"

static void *g_ctx;

void zap_limit_install(void *ctx) { g_ctx = ctx; }

/* Allocate `n` bytes through the accounted hook; return 1 if it succeeded (and
 * immediately free it, so `live_bytes` returns to its prior value), 0 if the hook
 * returned NULL (the cap was hit). Proves a NULL OOM result is observed by the C
 * library without a crash or a cross-boundary raise. */
int64_t zap_limit_alloc(int64_t n) {
    void *p = zap_ffi_alloc(g_ctx, (size_t)(n < 0 ? 0 : n));
    if (p) {
        zap_ffi_free(g_ctx, p);
        return 1;
    }
    return 0;
}
