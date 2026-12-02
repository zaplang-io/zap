# FFI-8 (#548) end-to-end: the zlib `zalloc`/`zfree` allocator-hook shape
# (docs/design/c-ffi.md §9 option 1). The library's calloc-shaped `zalloc(opaque,
# items, size)` + `zfree(opaque, address)` route, via a tier-2 vendored C adapter,
# to the accounted Zap `zap_ffi_calloc`/`zap_ffi_free`; the per-library allocator
# context travels through zlib's own `opaque` field (`ffi.allocator().opaque()`).
# Prints the C-side status (0 = zeroed + 16-aligned), the allocation count (5),
# and the live bytes after every free (0).
extern "c":
    def zap_zlib_install(cptr[cvoid] ctx) -> cvoid
    def zap_zlib_exercise() -> int64

link:
    source "csrc/shim.c"

def main():
    auto a = ffi.allocator()
    zap_zlib_install(a.opaque())
    auto rc = zap_zlib_exercise()
    print(rc)
    print(a.allocations())
    print(a.live_bytes())
