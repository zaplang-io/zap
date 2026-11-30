# Golden fixture: FFI-0 P-handoff vs LockOSThread (#540, Fork 4).
#
# A LockOSThread-pinned coroutine (runtime.lock_os_thread()) runs on a DEDICATED M
# that owns no P and is not in the handoff registry. When such a coroutine makes a
# blocking call, zap_entersyscall must take ONLY the GC-safe bracket and NOT hand
# off a P (there is none, and the coroutine must resume on its own M); the monitor
# retake pass (which scans the fixed P set) must never touch it. This fixture runs
# 4 pinned coroutines that each block several times AND 8 ordinary pool coroutines
# that block and DO rely on handoff, together on MAXPROCS=2 — so the pool blockers
# exhaust both Ps and only handoff keeps them (and the pinned ones) progressing.
#
# Correctness is proven by completion + the deterministic total: a pinned
# coroutine that was wrongly handed off / retaken, or a pool blocker that starved,
# would hang (60s harness timeout) or drop its contribution. sum 0..11 = 66.
# Identical under gc-immix and gc-boehm.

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

def main():
    auto done = channel[int64](32)
    # ids 0..3: pinned (dedicated M, no handoff).
    for k in range(4):
        spawn pinned(k, done)
    # ids 4..11: pool blockers (handoff).
    for k in range(8):
        spawn blocker(k + 4, done)
    int64 total = 0
    for k in range(12):
        total = total + <-done
    print("total", total)  # sum 0..11 = 66
