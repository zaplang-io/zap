/* FFI-8 (#548) end-to-end demonstrator — a zlib-`zalloc`/`zfree`-shaped library.
 * zlib's hooks are `void *(*zalloc)(void *opaque, uInt items, uInt size)` and
 * `void (*zfree)(void *opaque, void *address)`: the allocation is CALLOC-shaped
 * (items * size) and an `opaque` context travels with every call. This proves the
 * calloc path and that a per-instance `ffi.allocator()` context is carried through
 * the library's own `opaque` channel (so two allocators account independently).
 * The tier-2 adapter forwards zalloc -> zap_ffi_calloc and zfree -> zap_ffi_free. */
#include <stddef.h>
#include <stdint.h>

#include "zap_ffi_alloc.h"

typedef struct {
    void *(*zalloc)(void *opaque, unsigned items, unsigned size);
    void (*zfree)(void *opaque, void *address);
    void *opaque;
} z_streamish;

static void *shim_zalloc(void *opaque, unsigned items, unsigned size) {
    return zap_ffi_calloc(opaque, (size_t)items, (size_t)size);
}
static void shim_zfree(void *opaque, void *address) { zap_ffi_free(opaque, address); }

static z_streamish g_zs;

void zap_zlib_install(void *ctx) {
    g_zs.zalloc = shim_zalloc;
    g_zs.zfree = shim_zfree;
    g_zs.opaque = ctx;
}

/* Allocate 5 blocks of 4*16 = 64 zeroed bytes via the zalloc hook (verifying each
 * is zeroed and 16-aligned), then free them all through zfree. Returns 0 on
 * success, else: 1 not 16-aligned, 5 not zeroed, 6 allocation failed. */
#define NBLOCKS 5
int zap_zlib_exercise(void) {
    void *op = g_zs.opaque;
    unsigned char *blk[NBLOCKS];
    for (int i = 0; i < NBLOCKS; i++) {
        unsigned char *p = (unsigned char *)g_zs.zalloc(op, 4, 16);
        if (!p) {
            return 6;
        }
        if (((uintptr_t)p % 16) != 0) {
            return 1;
        }
        for (int j = 0; j < 64; j++) {
            if (p[j] != 0) {
                return 5;
            }
        }
        blk[i] = p;
    }
    for (int i = 0; i < NBLOCKS; i++) {
        g_zs.zfree(op, blk[i]);
    }
    return 0;
}
