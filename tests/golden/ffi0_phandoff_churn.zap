# Golden fixture: FFI-0 P-handoff — reacquire-ladder churn on MULTIPLE Ps (#540).
#
# `.env` sets MAXPROCS=4, so there are four processors. Two populations of
# coroutines hammer the handoff machinery differently:
#
#   * shortcall: many very brief blocking calls (1 us). Each usually returns
#     before the monitor retakes its P, so zap_exitsyscall reclaims the P on the
#     fast CAS path (rung a) — the hot quick-call path a real library's leaf calls
#     will take.
#   * longcall: a few long blocking calls (1 ms). The monitor retakes the P and
#     hands it to another M, so when the call returns zap_exitsyscall cannot CAS
#     its old P back and takes rung (b) (grab an idle P) or rung (c) (re-enqueue
#     the coroutine and park the M). With 8 longcalls and only 4 Ps, all four Ps
#     can be in _Psyscall at once — the acute multi-P case that needs handoff and
#     newm to keep running.
#
# Interleaving the two stresses the retake/reacquire churn and the idle-P / idle-M
# pairing (wakep). Every coroutine sends its id; the total (sum 0..15 = 120) is
# order-independent and identical under gc-immix and gc-boehm. Hangs if handoff
# regresses (60s harness timeout).

def shortcall(int64 id, int64 reps, channel[int64] done):
    for i in range(0, reps):
        runtime._syscall_sleep_ns(1000)  # 1 us: usually returns before retake (rung a)
    done <- id

def longcall(int64 id, channel[int64] done):
    for i in range(0, 3):
        runtime._syscall_sleep_ns(1000000)  # 1 ms: retaken -> rung b/c on return
    done <- id

def main():
    auto done = channel[int64](64)
    # ids 0..7: short quick calls (fast reacquire path).
    for k in range(8):
        spawn shortcall(k, 200, done)
    # ids 8..15: long blocking calls (monitor-retake + rung b/c).
    for k in range(8):
        spawn longcall(k + 8, done)
    int64 total = 0
    for k in range(16):
        total = total + <-done
    print("total", total)  # sum 0..15 = 120
