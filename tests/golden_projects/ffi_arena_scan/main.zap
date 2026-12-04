# FFI-11a (#2281) end-to-end: the EXPERIMENTAL conservatively-scanned C arena
# (docs/design/c-ffi.md §9 option 3 + Appendix A). With `ZAP_FFI_ARENA_SCAN=1`
# set (see the `env` sidecar), the precise Immix collector treats
# `a.c_allocator()` arena blocks as a non-moving conservative root region: a Zap
# heap object reachable ONLY through a pointer stored in C-arena memory stays live
# and is pinned (never relocated). Under the Boehm build the scanned arena is
# backed by Boehm's own scanned allocator, giving the same guarantee. The output
# is identical under both collectors.
#
# The proof: `stash()` builds a heap `bytearray` with a known 64-byte pattern,
# pins it to hand C the raw data-buffer pointer, and C copies that pointer into a
# word of scanned arena memory (and records a checksum of the bytes). When
# `stash()` returns the `bytearray` is dropped, so the data buffer is reachable
# ONLY via the pointer C stored in the arena. We then churn + force two
# `gc.collect()`s (driving evacuation), and C re-reads the stored pointer and
# re-checksums the bytes. A surviving, unmoved buffer => bytes intact => verify 0.
# Without the scan the buffer would be collected or moved and the stored raw
# pointer would dangle (that negative is exercised adversarially on the CI boxes).
#
# Prints: the store status (0 = pointer stored in a scanned arena slot), the
# allocation count (1), and the post-GC verify status (0 = C-held Zap object
# survived unmoved with its bytes intact).
extern "c":
    def zap_scan_install(cptr[cvoid] ctx) -> cvoid
    def zap_scan_store(cptr[cvoid] p, int64 n) -> int64
    def zap_scan_verify() -> int64

link:
    source "csrc/shim.c"

def churn(int64 n):
    # Allocate transient GC garbage to drive evacuation while the only reference to
    # the stashed buffer is the raw pointer C holds in scanned arena memory.
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]

def stash():
    # A heap bytearray whose data buffer becomes reachable ONLY through the pointer
    # C stores in scanned arena memory once this function returns and `ba` is
    # dropped. The 64-byte non-zero pattern makes a dangling/garbage read detectable.
    auto ba = bytearray(b"The quick brown fox jumps over the lazy dog, 0123456789 abcde!!")
    with pin(ba) as p:
        auto rc = zap_scan_store(p.ptr, p.len)
        print(rc)

def main():
    with arena(cap=1 << 20) as a:
        auto ca = a.c_allocator()
        zap_scan_install(ca.opaque())
        stash()
        print(ca.allocations())
        churn(200000)
        gc.collect()
        gc.collect()
        auto rc2 = zap_scan_verify()
        print(rc2)
