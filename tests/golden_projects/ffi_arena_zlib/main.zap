# FFI-11 (#551) end-to-end: the zlib `zalloc`/`zfree` allocator-hook shape routed
# into a scope-bound ARENA instead of system `malloc` (docs/design/c-ffi.md §9
# option 3 + Appendix A — the EXPERIMENTAL arena-backed C allocator). The library's
# calloc-shaped `zalloc(opaque, items, size)` + `zfree(opaque, address)` route, via
# a tier-2 vendored C adapter, to the arena-backed `zap_ffi_arena_calloc`/`_free`;
# the per-library context travels through zlib's own `opaque` field
# (`a.c_allocator().opaque()`). This proves the calloc path, 16-alignment + zeroing,
# the per-instance opaque-carried accounting, and — the GC-critical property — that
# the C-held arena pointers survive GC evacuation unmoved (the arena region is
# non-moving), by forcing collections while C still holds them and re-reading.
# Prints: the exercise status (0 = zeroed + 16-aligned + pattern written), the
# allocation count (5), and the post-GC verify status (0 = C-held bytes intact).
extern "c":
    def zap_zlib_install(cptr[cvoid] ctx) -> cvoid
    def zap_zlib_exercise() -> int64
    def zap_zlib_verify() -> int64

link:
    source "csrc/shim.c"

def churn(int64 n):
    # Allocate transient GC garbage to drive evacuation while the arena-backed C
    # blocks are live and held only by C.
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]

def main():
    with arena(cap=1 << 20) as a:
        auto ca = a.c_allocator()
        zap_zlib_install(ca.opaque())
        auto rc = zap_zlib_exercise()
        print(rc)
        print(ca.allocations())
        churn(200000)
        gc.collect()
        gc.collect()
        auto rc2 = zap_zlib_verify()
        print(rc2)
