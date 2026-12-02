/* FFI-11 (#551) end-to-end demonstrator — a zlib-`zalloc`/`zfree`-shaped library
 * whose allocations are routed into a Zap ARENA (docs/design/c-ffi.md §9 option 3
 * + Appendix A). zlib's hooks are `void *(*zalloc)(void *opaque, uInt items, uInt
 * size)` and `void (*zfree)(void *opaque, void *address)`: the allocation is
 * CALLOC-shaped and an `opaque` context travels with every call. The tier-2
 * adapter forwards zalloc -> zap_ffi_arena_calloc and zfree -> zap_ffi_arena_free;
 * the opaque is the token from `a.c_allocator().opaque()`, so the allocations land
 * in that arena's non-moving, bulk-freed region. */
#include <stddef.h>
#include <stdint.h>

#include "zap_ffi_arena.h"

typedef struct {
    void *(*zalloc)(void *opaque, unsigned items, unsigned size);
    void (*zfree)(void *opaque, void *address);
    void *opaque;
} z_streamish;

static void *shim_zalloc(void *opaque, unsigned items, unsigned size) {
    return zap_ffi_arena_calloc(opaque, (size_t)items, (size_t)size);
}
static void shim_zfree(void *opaque, void *address) { zap_ffi_arena_free(opaque, address); }

static z_streamish g_zs;

#define NBLOCKS 5
#define BLKSZ 64 /* 4 * 16 */
static unsigned char *g_blk[NBLOCKS];

void zap_zlib_install(void *ctx) {
    g_zs.zalloc = shim_zalloc;
    g_zs.zfree = shim_zfree;
    g_zs.opaque = ctx;
}

/* Allocate 5 blocks of 4*16 = 64 zeroed bytes via the zalloc hook (verifying each
 * is zeroed and 16-aligned), then write a per-block pattern and retain the
 * pointers in C. Returns 0 on success, else: 1 not 16-aligned, 5 not zeroed,
 * 6 allocation failed. */
int zap_zlib_exercise(void) {
    void *op = g_zs.opaque;
    for (int i = 0; i < NBLOCKS; i++) {
        unsigned char *p = (unsigned char *)g_zs.zalloc(op, 4, 16);
        if (!p) {
            return 6;
        }
        if (((uintptr_t)p % 16) != 0) {
            return 1;
        }
        for (int j = 0; j < BLKSZ; j++) {
            if (p[j] != 0) {
                return 5;
            }
        }
        for (int j = 0; j < BLKSZ; j++) {
            p[j] = (unsigned char)(i * 7 + j);
        }
        g_blk[i] = p;
    }
    return 0;
}

/* Re-read the 5 C-held blocks AFTER the Zap side forced GC collections: the arena
 * region is non-moving (the evacuator skips arena blocks), so the pointers C holds
 * and the bytes they point at must be intact. Then free them through zfree (a
 * no-op; the region is bulk-freed at the `with arena` block exit). Returns 0 on
 * success, else 2 (a byte was moved/corrupted). */
int zap_zlib_verify(void) {
    for (int i = 0; i < NBLOCKS; i++) {
        for (int j = 0; j < BLKSZ; j++) {
            if (g_blk[i][j] != (unsigned char)(i * 7 + j)) {
                return 2;
            }
        }
    }
    for (int i = 0; i < NBLOCKS; i++) {
        g_zs.zfree(g_zs.opaque, g_blk[i]);
    }
    return 0;
}
