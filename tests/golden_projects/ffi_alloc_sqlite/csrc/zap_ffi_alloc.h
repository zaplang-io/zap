/* zap_ffi_alloc.h — the FFI-8 (#548) accounted-allocator primitives a `-sys`
 * wrapper's tier-2 adapter forwards to (docs/design/c-ffi.md §9 option 1). These
 * symbols are defined by the Zap runtime (crates/codegen/src/zaprt.c); a vendored
 * C adapter `#include`s this header (resolved by the FFI-7 `-I<package-dir>` the
 * vendored-C compile adds) and links against the runtime. The canonical copy of
 * this header lives at crates/codegen/include/zap_ffi_alloc.h; a `-sys` package
 * vendors it beside its adapter, exactly as it vendors any C header. */
#ifndef ZAP_FFI_ALLOC_H
#define ZAP_FFI_ALLOC_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The accounting target. `ctx` is the token from `ffi.allocator().opaque()` (or
 * NULL for the process-global default context). Each returns a 16-aligned pointer
 * or NULL (the C library's OOM path — never raises). */
void *zap_ffi_alloc(void *ctx, size_t n);
void zap_ffi_free(void *ctx, void *p);
void *zap_ffi_realloc(void *ctx, void *p, size_t n);
void *zap_ffi_calloc(void *ctx, size_t count, size_t size);
/* The requested size of a live allocation (for a library's own `xSize` hook). */
size_t zap_ffi_usable(void *p);

#ifdef __cplusplus
}
#endif

#endif /* ZAP_FFI_ALLOC_H */
