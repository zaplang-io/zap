# Golden fixture: FFI-4 memory & lifetimes user surface (#544, epic #539).
#
# A merged positive fixture (#2206): one program, one compile/link/run, each case
# prints a `== case: <stem> ==` banner (stems sorted). Every case is deterministic
# under BOTH collectors (gc-immix + gc-boehm), so the output is identical whichever
# the CI matrix builds. The GC-timing-sensitive invariants (handle survives GC +
# release-then-collect frees it, generation-tag ABA safety, atomic-leaf non-scan,
# finalizer-fires-once) live in the immix-only `gc.rs` self-tests; this fixture
# exercises the user-facing `ffi.*` surface end to end.
#
# `zap_ffitest_strlen` / `zap_ffitest_sum_bytes` are test-only C shims compiled
# into the runtime (zaprt.c), called here via `extern "c"`.
#
# - bytearray_sum : `with pin(bytearray)` borrows the mutable buffer's separate
#                   atomic data as (ptr, len); C reads it back (sum of its bytes).
# - cstr_selftest : str <-> cstr marshalling round-trips (non-ASCII + empty), in
#                   the runtime self-test (`ffi.to_cstr`/`ffi.from_cstr` semantics).
# - cstr_strlen   : `ffi.to_cstr(s)` copies into a NUL-terminated buffer; pinned,
#                   its `p.ptr` is a valid C string whose `strlen` is the length.
# - embedded_nul  : `ffi.to_cstr` of a buffer with an embedded NUL raises ValueError
#                   (a C string cannot carry a NUL; matches the os NUL-check class).
# - handle        : `ffi.root(obj)` returns a releasable Handle; `.release()` is
#                   explicit and idempotent (a second release is a safe no-op).
# - leaf_sum      : `with leaf(n) as b:` is a zeroed, pointer-free buffer, pinned
#                   for the block; its (ptr, len) hand to C and read back all-zero.

extern "c":
    def zap_ffitest_strlen(cstr s) -> int64
    def zap_ffitest_sum_bytes(cptr[cvoid] p, int64 n) -> int64

def main():
    print("== case: bytearray_sum ==")
    auto c0_ba = bytearray(b"abc")
    with pin(c0_ba) as c0_p:
        print(zap_ffitest_sum_bytes(c0_p.ptr, c0_p.len))

    print("== case: cstr_selftest ==")
    print(runtime._ffi_cstr_selftest())

    print("== case: cstr_strlen ==")
    auto c2_cs = ffi.to_cstr("hello")
    with pin(c2_cs) as c2_p:
        print(zap_ffitest_strlen(c2_p.ptr))

    print("== case: embedded_nul ==")
    try:
        auto c3_bad = ffi.to_cstr(b"a\x00b")
        print("no raise")
    except ValueError:
        print("caught")

    print("== case: handle ==")
    auto c4_s = "retained by C"
    auto c4_h = ffi.root(c4_s)
    c4_h.release()
    c4_h.release()
    print("ok")

    print("== case: leaf_sum ==")
    with leaf(8) as c5_b:
        print(zap_ffitest_sum_bytes(c5_b.ptr, c5_b.len))
