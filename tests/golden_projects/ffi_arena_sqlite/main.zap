# FFI-11 (#551) end-to-end: the SQLite `sqlite3_mem_methods` allocator shape
# ({xMalloc, xFree, xRealloc, xSize}, int-sized) routed into a scope-bound ARENA
# (docs/design/c-ffi.md §9 option 3 + Appendix A). A tier-2 vendored C adapter
# forwards the hooks to the arena-backed `zap_ffi_arena_alloc`/`_free`/`_realloc`/
# `_usable`; the context travels through SQLite's `pAppData` (here the
# `a.c_allocator().opaque()` token). The C-side exercise proves, internally:
# 16-alignment, `xSize` == requested (the 16-byte header), realloc-GROW preserves
# contents + reports the new size, realloc-SHRINK is in place, `xFree` is a no-op
# (the region is bulk-freed at block exit), and — past the arena's `cap` — a hook
# returns NULL (the library's OOM path) WITHOUT raising across the C boundary.
# Prints the exercise status (0 = all checks passed) and the allocation count (2:
# one xMalloc + one realloc-grow; the shrink is in place and the capped request
# fails before counting).
extern "c":
    def zap_sqlite_install(cptr[cvoid] ctx) -> cvoid
    def zap_sqlite_exercise() -> int64

link:
    source "csrc/shim.c"

def main():
    with arena(cap=1 << 16) as a:
        auto ca = a.c_allocator()
        zap_sqlite_install(ca.opaque())
        auto rc = zap_sqlite_exercise()
        print(rc)
        print(ca.allocations())
