# FFI-8 (#548) end-to-end: the `Allocator.set_limit(n)` soft cap (docs/design/
# c-ffi.md §9 option 1). With a 100-byte cap, an allocation under the cap succeeds
# (1) and one over it returns NULL — the C library's OOM path — without a crash or
# a raise across the boundary (0). Clearing the cap (`set_limit(0)`) lets the large
# allocation through (1). Each probe frees immediately, so `live_bytes` ends at 0.
extern "c":
    def zap_limit_install(cptr[cvoid] ctx) -> cvoid
    def zap_limit_alloc(int64 n) -> int64

link:
    source "csrc/shim.c"

def main():
    auto a = ffi.allocator()
    zap_limit_install(a.opaque())
    a.set_limit(100)
    print(zap_limit_alloc(50))
    print(zap_limit_alloc(200))
    a.set_limit(0)
    print(zap_limit_alloc(200))
    print(a.live_bytes())
