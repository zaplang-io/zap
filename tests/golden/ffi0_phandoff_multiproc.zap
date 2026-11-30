# Merged golden fixtures (zaplang-io/zap#2206 convention): FFI-0 P-handoff on
# MULTIPLE processors (#540). Two cases, one compile+link+run cycle, banner
# `== case: <stem> ==` localizes a diff (cases in sorted stem order). `.env` sets
# MAXPROCS=4 so the handoff machinery is exercised with real parallelism (steal
# across Ps, several Ps in _Psyscall at once, idle-P/idle-M pairing) — the paths
# the single-P acute case (ffi0_phandoff_stress, MAXPROCS=1) cannot reach. Both
# totals are order-independent, identical under gc-immix and gc-boehm; either case
# hangs (60s harness timeout) if P-handoff regresses. `.env` also shortens the
# monitor slice (ZAP_PREEMPT_SLICE_US) and the retake threshold (ZAP_FFI_RETAKE_US)
# so retake fires promptly without depending on wall-clock timing.
#
# `runtime._syscall_sleep_ns(ns)` is the FFI-0 test hook: a simulated synchronous
# blocking C call (a nanosleep bracketed in zap_entersyscall/zap_exitsyscall).

# === case: lockthread ===
# FFI-0 vs LockOSThread (Fork 4). A pinned coroutine runs on a DEDICATED M that
# owns no P and is not in the handoff registry: its blocking call takes only the
# GC-safe bracket (no handoff) and the monitor retake never touches it. 4 pinned
# coroutines block alongside 8 ordinary pool blockers that DO rely on handoff, on
# the same 4 Ps. A pinned coroutine wrongly handed off, or a pool blocker that
# starved, would hang or drop its contribution. Each sends its id; sum 0..11 = 66.

def pinned(int64 id, channel[int64] done):
    runtime.lock_os_thread()
    for i in range(0, 3):
        runtime._syscall_sleep_ns(500000)  # blocking call on the dedicated M: no handoff
    runtime.unlock_os_thread()
    done <- id

def blocker(int64 id, channel[int64] done):
    for i in range(0, 3):
        runtime._syscall_sleep_ns(500000)  # pool coroutine: relies on P-handoff
    done <- id

def c0_main():
    auto done = channel[int64](32)
    for k in range(4):
        spawn pinned(k, done)  # ids 0..3 (dedicated M, no handoff)
    for k in range(8):
        spawn blocker(k + 4, done)  # ids 4..11 (pool, handoff)
    int64 total = 0
    for k in range(12):
        total = total + <-done
    print("total", total)  # sum 0..11 = 66

# === case: reacquire_churn ===
# Two populations hammer the exitsyscall reacquire ladder differently:
#   * shortcall: many 1 us calls that usually return before the monitor retakes
#     the P, so exitsyscall reclaims it on the fast CAS path (rung a).
#   * longcall: a few 1 ms calls the monitor retakes and hands to another M, so
#     exitsyscall takes rung (b) (idle P) or rung (c) (re-enqueue + park). With 8
#     longcalls and only 4 Ps, all four Ps can be in _Psyscall at once.
# Each coroutine sends its id; total = sum 0..15 = 120.

def shortcall(int64 id, int64 reps, channel[int64] done):
    for i in range(0, reps):
        runtime._syscall_sleep_ns(1000)  # 1 us: usually returns before retake (rung a)
    done <- id

def longcall(int64 id, channel[int64] done):
    for i in range(0, 3):
        runtime._syscall_sleep_ns(1000000)  # 1 ms: retaken -> rung b/c on return
    done <- id

def c1_main():
    auto done = channel[int64](64)
    for k in range(8):
        spawn shortcall(k, 200, done)  # ids 0..7
    for k in range(8):
        spawn longcall(k + 8, done)  # ids 8..15
    int64 total = 0
    for k in range(16):
        total = total + <-done
    print("total", total)  # sum 0..15 = 120

def main():
    print("== case: lockthread ==")
    c0_main()
    print("== case: reacquire_churn ==")
    c1_main()
