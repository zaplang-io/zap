# Golden fixture: FFI-6b callback error-return sentinel (#2260; docs/design/c-ffi.md §6).
#
# A merged positive fixture (#2206): one program, one compile/link/run, each case
# prints a `== case: <stem> ==` banner (stems sorted). Deterministic under BOTH
# collectors (gc-immix + gc-boehm) and ASan-clean, so the output is identical
# whichever the CI matrix builds.
#
# FFI-6 v1 ABORTS when an uncaught Zap exception reaches a C callback boundary.
# FFI-6b lets the author wrap the coercion with `ffi.callback(f, on_uncaught=<s>)`:
# the synthesized trampoline then CATCHES the exception at its landing pad,
# balances the catch, marks the thread GC-safe, and RETURNS the sentinel `<s>` to
# C instead of aborting — so the C library's own error path runs and the program
# continues. The reverse-boundary GC re-entry (`zap_ffi_cb_enter`) is unchanged.
#
# - continue   : after a callback raises and returns its sentinel, main keeps
#                running and allocates/churns normally (the swallow left the
#                mutant thread in a clean GC-safe state — no corruption, no abort).
# - raise_int  : the callback raises; the C shim (which returns `cb(x)`) observes
#                the -1 sentinel the trampoline returned, NOT a process abort.
# - raise_spawn: the SAME raising callback fires on a thread C spawned itself (raw
#                pthread_create); the exception is caught at the boundary and the
#                sentinel returned — the foreign-thread `zap_ffi_cb_leave` on the
#                exception edge marks it GC-safe correctly.
# - succeed    : a wrapped callback that does NOT raise returns its normal value;
#                the sentinel applies ONLY on an uncaught exception.

extern "c":
    def zap_cbtest_call1(cfn[(int64) -> int64] cb, int64 x) -> int64
    def zap_cbtest_spawn_call1(cfn[(int64) -> int64] cb, int64 x) -> int64

# A callback that raises on a negative input and otherwise doubles.
def may_raise(int64 n) -> int64:
    if n < 0:
        raise ValueError("negative input")
    return n * 2

def main():
    print("== case: continue ==")
    # A sentinel-returning (raising) callback, then ordinary allocating work: a
    # clean finish proves the swallow did not corrupt the GC/thread state.
    print(zap_cbtest_call1(ffi.callback(may_raise, on_uncaught=-1), -5))
    int64 acc = 0
    for i in range(0, 1000):
        auto g = [i, i + 1]
        acc = acc + g[0]
    print("ok")

    print("== case: raise_int ==")
    # The callback raises; the trampoline returns the -1 sentinel to C (no abort).
    print(zap_cbtest_call1(ffi.callback(may_raise, on_uncaught=-1), -1))

    print("== case: raise_spawn ==")
    # Same, on a thread C spawned itself (the foreign-thread reverse boundary).
    print(zap_cbtest_spawn_call1(ffi.callback(may_raise, on_uncaught=-1), -1))

    print("== case: succeed ==")
    # No raise → the callback's normal value flows back (sentinel only on raise).
    print(zap_cbtest_call1(ffi.callback(may_raise, on_uncaught=-1), 21))
