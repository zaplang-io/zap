/* zap_ffi_arena.h — the FFI-11 (#551) EXPERIMENTAL arena-backed C allocator
 * primitives a `-sys` wrapper's tier-2 adapter forwards to (docs/design/c-ffi.md
 * §9 option 3 + Appendix A). These symbols are defined by the Zap runtime
 * (crates/codegen/src/zaprt.c); a vendored C adapter `#include`s this header
 * (resolved by the FFI-7 `-I<package-dir>` the vendored-C compile adds) and links
 * against the runtime. The canonical copy lives at
 * crates/codegen/include/zap_ffi_arena.h; a `-sys` package vendors it beside its
 * adapter, exactly as it vendors any C header (and as FFI-8 vendors
 * zap_ffi_alloc.h).
 *
 * `ctx` is the token from a `with arena(...) as a:` handle's
 * `a.c_allocator().opaque()`; it routes the allocation into that arena's
 * non-moving, bulk-freed region. EXPERIMENTAL and sound ONLY for a trusted leaf
 * library allocating synchronously, on the calling coroutine's own thread, inside
 * the `with arena` block (see c-ffi.md §9/§A). `free` is a no-op (the region is
 * bulk-freed at block exit); each pointer is 16-aligned; a NULL return is the
 * arena cap / heap-OOM path (the library's own OOM path — never raises). */
#ifndef ZAP_FFI_ARENA_H
#define ZAP_FFI_ARENA_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Allocate `n` bytes in the arena `ctx` points at; 16-aligned, or NULL on
 * cap/OOM. */
void *zap_ffi_arena_alloc(void *ctx, size_t n);
/* No-op: the whole arena region is freed at the `with arena` block exit. */
void zap_ffi_arena_free(void *ctx, void *p);
/* realloc(NULL,n)==alloc; realloc(p,0) returns NULL; a grow copies into a fresh
 * arena block (the old one is reclaimed at close). NULL on OOM leaves `p` valid. */
void *zap_ffi_arena_realloc(void *ctx, void *p, size_t n);
/* calloc shape (zlib `zalloc(opaque,items,size)`): overflow-checked, zeroed. */
void *zap_ffi_arena_calloc(void *ctx, size_t count, size_t size);
/* The requested size of a live allocation (for a library's own `xSize` hook,
 * e.g. SQLite's `sqlite3_mem_methods.xSize`); 0 for NULL. */
size_t zap_ffi_arena_usable(void *p);

#ifdef __cplusplus
}
#endif

#endif /* ZAP_FFI_ARENA_H */
