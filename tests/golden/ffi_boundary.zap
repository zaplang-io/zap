# Golden fixture: FFI-3 C-call boundary + the `pin` region (#543, epic #539).
#
# A merged positive fixture (#2206): one program, one compile/link/run, each case
# prints a `== case: <stem> ==` banner (stems sorted). Every case is deterministic
# under BOTH collectors (gc-immix + gc-boehm), so the output is identical whichever
# the CI matrix builds.
#
# `zap_ffitest_add` / `zap_ffitest_sum_bytes` are test-only C shims compiled into
# the runtime (zaprt.c), called here via `extern "c"`. The call is a direct C call
# wrapped in the FFI-0 GC-safe boundary bracket (zap_entersyscall/zap_exitsyscall):
# the blocked thread is a safepoint and C frames are opaque to the collector (§2.3
# Rule 3). `with pin(buf) as p:` excludes `buf` from the moving collector for the
# block (§2.2 Rule 1) so its address (`p.ptr`, `p.len`) can be handed to C; the
# handle self-tests (rooting + finalizer) live in the immix-only gc.rs suite.
#
# - call_return : a C function is callable and returns the right scalar.
# - move_stress : a pinned buffer handed to C stays valid across a forced GC — the
#                 sum before and after heavy allocation (which triggers collections,
#                 and under immix an evacuation the pin must prevent) is unchanged.
# - pin_sum     : `p.ptr`/`p.len` address the pinned buffer's bytes correctly.
# - unwind_unpin: an exception thrown inside a `with pin` region is caught outside
#                 and the buffer is unpinned on the unwind path, so the region is
#                 reusable afterward (no leak / double-unpin — ASan-clean in CI).

extern "c":
    def zap_ffitest_add(int64 a, int64 b) -> int64
    def zap_ffitest_sum_bytes(cptr[cvoid] p, int64 n) -> int64

def main():
    print("== case: call_return ==")
    print(zap_ffitest_add(2, 40))

    print("== case: move_stress ==")
    bytes mbuf = b"abcdefghij"
    with pin(mbuf) as p:
        int64 before = zap_ffitest_sum_bytes(p.ptr, p.len)
        # Churn the heap so a collection (and, under immix, an evacuation) fires
        # while the buffer is pinned. A correct pin keeps it fixed and intact.
        int64 acc = 0
        for i in range(0, 50000):
            auto garbage = [i, i + 1, i + 2]
            acc = acc + garbage[0]
        int64 after = zap_ffitest_sum_bytes(p.ptr, p.len)
        print(before)
        print(after)

    print("== case: pin_sum ==")
    bytes hbuf = b"hello"
    with pin(hbuf) as hp:
        print(zap_ffitest_sum_bytes(hp.ptr, hp.len))

    print("== case: unwind_unpin ==")
    bytes ubuf = b"xy"
    try:
        with pin(ubuf) as up:
            if zap_ffitest_sum_bytes(up.ptr, up.len) > 0:
                raise ValueError("boom")
    except ValueError:
        print("caught")
    # The region was unpinned on the unwind path, so pinning the same buffer again
    # works — proving the cleanup ran and nothing leaked a pin.
    with pin(ubuf) as up2:
        print(zap_ffitest_sum_bytes(up2.ptr, up2.len))
