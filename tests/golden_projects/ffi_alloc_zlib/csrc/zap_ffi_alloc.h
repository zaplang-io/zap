/* zap_ffi_alloc.h — the FFI-8 (#548) accounted-allocator primitives a `-sys`
 * wrapper's tier-2 adapter forwards to (docs/design/c-ffi.md §9 option 1). Defined
 * by the Zap runtime (crates/codegen/src/zaprt.c); a vendored adapter `#include`s
 * this header (FFI-7 `-I<package-dir>`) and links against the runtime. Canonical
 * copy: crates/codegen/include/zap_ffi_alloc.h. */
#ifndef ZAP_FFI_ALLOC_H
#define ZAP_FFI_ALLOC_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

void *zap_ffi_alloc(void *ctx, size_t n);
void zap_ffi_free(void *ctx, void *p);
void *zap_ffi_realloc(void *ctx, void *p, size_t n);
void *zap_ffi_calloc(void *ctx, size_t count, size_t size);
size_t zap_ffi_usable(void *p);

#ifdef __cplusplus
}
#endif

#endif /* ZAP_FFI_ALLOC_H */
