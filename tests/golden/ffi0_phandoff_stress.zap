# Golden fixture: FFI-0 scheduler P-handoff — the ACUTE single-P case (#540).
#
# `runtime._syscall_sleep_ns(ns)` is the FFI-0 test hook: a simulated synchronous
# blocking C call (a nanosleep bracketed in zap_entersyscall/zap_exitsyscall). It
# blocks the OS thread (M) the coroutine runs on — exactly like a real extern C
# call will (FFI-3) — and marks the M's P eligible for handoff.
#
# The `.env` pins MAXPROCS=1, so there is a SINGLE processor P. 16 coroutines each
# make several blocking calls; if the one M that owns P simply blocked in each
# call, every other coroutine would starve and the program would never finish. It
# finishes only because the preemption monitor RETAKES the P while its owner is
# blocked and hands it to a fresh/idle M (newm), so the 8 allocator coroutines and
# the other blockers keep running on another M. A regression that breaks handoff
# makes this hang (the golden harness reports a 60s timeout); with handoff it
# finishes in well under a second.
#
# It also exercises GC-during-syscall: the 8 allocators churn the heap (triggering
# collections) while up to 16 blockers sit inside simulated syscalls — those
# blockers are GC-safe (zap_enter_blocking flushed their roots into their G), so a
# collection proceeds without waiting on them and never reclaims their live state.
#
# Every coroutine sends a deterministic value over the channel; the total is
# order-independent, so the output is the same under gc-immix and gc-boehm and
# whatever order the scheduler interleaves. `.env` also shortens the monitor slice
# (ZAP_PREEMPT_SLICE_US) and the retake threshold (ZAP_FFI_RETAKE_US) so retake
# fires promptly without relying on wall-clock timing.

def blocker(int64 id, channel[int64] done):
    # Several simulated blocking C calls. Under MAXPROCS=1 each one strands the
    # single P until the monitor retakes it, so progress proves P-handoff.
    for i in range(0, 4):
        runtime._syscall_sleep_ns(500000)  # 0.5 ms > monitor slice -> retaken
    done <- id

def allocator(int64 id, int64 reps, channel[int64] done):
    # Heavy allocation -> frequent collections while the blockers are in syscalls.
    int64 acc = 0
    for i in range(0, reps):
        auto garbage = [i, i + 1, i + 2]
        acc = acc + garbage[1] + id
    done <- acc

def main():
    auto done = channel[int64](64)
    # ids 0..15: blocking coroutines (sum of ids = 120).
    for k in range(16):
        spawn blocker(k, done)
    # ids 0..7: allocators. For id, acc = sum_{i=1}^{reps} i + reps*id
    #         = reps*(reps+1)/2 + reps*id. reps = 20000 -> 200010000 + 20000*id.
    # Sum over id 0..7 = 8*200010000 + 20000*28 = 1600080000 + 560000 = 1600640000.
    for k in range(8):
        spawn allocator(k, 20000, done)
    int64 total = 0
    for k in range(24):
        total = total + <-done
    # 120 (blockers) + 1600640000 (allocators) = 1600640120.
    print("total", total)
