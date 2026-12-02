# FFI-8 (#548) end-to-end: per-library allocator hooks, the default allocator
# strategy (docs/design/c-ffi.md §9 option 1). `ffi.allocator()` creates an
# accounted, system-`malloc`-backed passthrough context; its `.opaque()` token is
# handed to a C library's own allocator-registration API (here a SQLite
# `sqlite3_mem_methods`-shaped shim). The library's malloc/free/realloc/xSize then
# route through a tier-2 vendored C adapter to the accounted Zap primitives. The C
# shim self-checks 16-byte (max_align_t) alignment, realloc content preservation,
# and `xSize`-reports-the-request; the Zap side asserts the cross-boundary
# accounting. Prints: the C-side status (0 = all invariants held), the allocation
# count (7 mallocs + 1 calloc; an in-place realloc is not a new allocation), the
# live bytes after every free (0), and the cumulative requested total
# (1140 + 80 calloc + 1900 realloc growth = 3120).
extern "c":
    def zap_sqlite_install(cptr[cvoid] ctx) -> cvoid
    def zap_sqlite_exercise() -> int64

link:
    source "csrc/shim.c"

def main():
    auto a = ffi.allocator()
    zap_sqlite_install(a.opaque())
    auto rc = zap_sqlite_exercise()
    print(rc)
    print(a.allocations())
    print(a.live_bytes())
    print(a.total_bytes())
