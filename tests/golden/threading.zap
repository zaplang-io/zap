# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 10 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import time
import math
import gc
import os

# === case: threading_counter ===
# Golden (I#175): N Python-threading-shaped OS threads each do atomic add(1) on
# ONE shared Atomic[int64] box, joined by the caller. Mirrors atomic_counter but
# over real OS threads instead of coroutines: each Thread is a coroutine pinned
# to its own dedicated OS thread (beyond MAXPROCS), so the shared box is reached
# through the ordinary shadow-stack roots and the add is still an indivisible
# atomicrmw. The exact total (8 * 10000) proves no lost updates and a clean join
# across both collectors; no heap-byte assertions (order-independent sum).
def worker(Atomic[int64] a, int64 iters):
    for i in range(0, iters):
        a.add(1)

def c0_main() -> int64:
    Atomic[int64] a = Atomic(0)
    auto iters = 10000
    list[Thread] ts = []
    for k in range(0, 8):
        ts.append(threading.Thread(target=lambda: worker(a, iters)))
    for t in ts:
        t.start()
    for t in ts:
        t.join()
    print(a.load())
    return 0

# === case: threading_daemon ===
# Golden (I#175): a daemon thread must NOT keep the program alive. main starts a
# daemon Thread that sleeps forever and never join()s it, then returns. A daemon
# thread's dedicated OS thread is excluded from every program-exit join barrier
# (ded_joinable=0 and not registered in g_live), so the process exits promptly
# and prints only "main done" — if daemon exclusion were broken this would hang
# until the 60s harness timeout. Deterministic output; no heap-byte assertions.

def spin():
    while True:
        time.sleep(0.05)

def c1_main() -> int64:
    auto t = threading.Thread(target=spin, daemon=True)
    t.start()
    print("main done")
    return 0

# === case: threading_event ===
# Golden (I#175): cross-thread Event signaling. A worker thread blocks in
# e.wait() until main calls e.set_(); the join then guarantees the worker ran,
# so the shared cell reads 7 deterministically regardless of which side reaches
# the event first.
def waiter(Event e, list[int64] out):
    e.wait()
    out[0] = 7

def c2_main() -> int64:
    auto e = threading.Event()
    list[int64] out = [0]
    auto t = threading.Thread(target=lambda: waiter(e, out))
    t.start()
    e.set_()
    t.join()
    print(out[0])
    return 0

# === case: threading_primitives ===
# Golden (I#175): single-thread mechanics of the shared sync primitives through
# the Python-shaped threading surface — RLock reentrancy, Semaphore permit
# counting with a timed acquire, Event set/clear/is_set/timed-wait, and the
# Condition acquire/notify/release path with no waiter. Deterministic outcomes
# (the two timed waits elapse their short timeout and report False); no
# heap-byte assertions.
def b2i(bool x) -> int64:
    if x:
        return 1
    return 0

def c3_main() -> int64:
    auto r = threading.RLock()
    r.acquire()
    r.acquire()
    print(b2i(r.try_acquire()))
    r.release()
    r.release()
    r.release()

    auto s = threading.Semaphore(2)
    s.acquire()
    s.acquire()
    print(b2i(s.acquire_timeout(0.01)))
    s.release()
    print(b2i(s.acquire_timeout(0.01)))

    auto e = threading.Event()
    print(b2i(e.is_set()))
    e.set_()
    print(b2i(e.is_set()))
    e.wait()
    print(b2i(e.wait_timeout(0.01)))
    e.clear()
    print(b2i(e.is_set()))
    print(b2i(e.wait_timeout(0.01)))

    auto c = threading.Condition()
    c.acquire()
    c.notify(1)
    c.notify_all()
    c.release()

    print(999)
    return 0

# Exercise both join forms before start and from the target itself. The gate
# holds the target alive while main attempts the second start.
def lifecycle_target(list[Thread] threads, Event gate, Atomic[int64] checks):
    try:
        threads[0].join()
    except RuntimeError as e:
        checks.add(1)
    try:
        threads[0].join_timeout(0.0)
    except RuntimeError as e:
        checks.add(1)
    gate.wait()

def lifecycle():
    auto gate = threading.Event()
    Atomic[int64] checks = Atomic(0)
    list[Thread] threads = []
    auto t = threading.Thread(target=lambda: lifecycle_target(threads, gate, checks))
    threads.append(t)
    try:
        t.join()
    except RuntimeError as e:
        checks.add(1)
    try:
        t.join_timeout(0.0)
    except RuntimeError as e:
        checks.add(1)
    t.start()
    try:
        t.start()
    except RuntimeError as e:
        checks.add(1)
    print(t.is_alive())
    gate.set_()
    t.join()
    t.join()
    print(t.join_timeout(0.0))
    print(t.is_alive())
    try:
        t.start()
    except RuntimeError as e:
        checks.add(1)
    print(checks.load())

def condition_intruder(Condition c, Atomic[int64] failures):
    try:
        c.release()
    except RuntimeError as e:
        failures.add(1)
    try:
        c.notify()
    except RuntimeError as e:
        failures.add(1)
    try:
        c.notify_all()
    except RuntimeError as e:
        failures.add(1)
    try:
        c.wait()
    except RuntimeError as e:
        failures.add(1)

def primitive_misuse():
    Atomic[int64] failures = Atomic(0)
    auto lock = threading.Lock()
    try:
        lock.release()
    except RuntimeError as e:
        failures.add(1)
    auto rlock = threading.RLock()
    try:
        rlock.release()
    except RuntimeError as e:
        failures.add(1)
    try:
        auto invalid = threading.Semaphore(-1)
    except ValueError as e:
        failures.add(1)
    auto c = threading.Condition()
    condition_intruder(c, failures)
    with c:
        with c:
            auto intruder = threading.Thread(
                target=lambda: condition_intruder(c, failures),
            )
            intruder.start()
            intruder.join()
            c.notify()
        c.notify_all()
    print(failures.load())

def timed_worker(Event e, sync.WaitGroup done, Atomic[int64] checks, Event ready):
    ready.set_()
    if e.wait_timeout(2.0):
        checks.add(1)
    sync.done(done)

def timed_signal(Event e):
    gc.collect()
    e.set_()

def timed_waits():
    auto e = threading.Event()
    auto ready = threading.Event()
    auto done = sync.waitgroup()
    Atomic[int64] checks = Atomic(0)
    sync.add(done, 1)
    spawn timed_worker(e, done, checks, ready)
    ready.wait()
    spawn timed_signal(e)
    sync.wait(done)

    if not sync.event_wait_timeout(sync.event(), -0.1):
        checks.add(1)
    try:
        e.wait_timeout(math.inf)
    except OverflowError as error:
        checks.add(1)
    try:
        e.wait_timeout(threading.TIMEOUT_MAX + 1.0)
    except OverflowError as error:
        checks.add(1)
    try:
        e.wait_timeout(math.nan)
    except ValueError as error:
        checks.add(1)
    auto lock = threading.Lock()
    try:
        lock.acquire_timeout(-2.0)
    except ValueError as error:
        checks.add(1)
    if lock.acquire_timeout(-1.0):
        lock.release()
        checks.add(1)
    print(checks.load())

def signature_parity():
    auto l = threading.Lock()
    print(l.acquire(blocking=False))
    print(l.locked())
    print(l.acquire(timeout=0.0))
    l.release()
    print(l.locked())
    auto r = threading.RLock()
    print(r.acquire(timeout=0.0))
    print(r.acquire(blocking=False))
    r.release()
    r.release()

    auto e = threading.Event()
    print(e.wait(timeout=0.0))
    e.set()
    print(e.wait(timeout=None))

    auto s = threading.Semaphore(value=0)
    print(s.try_acquire())
    s.release(n=2)
    print(s.acquire(blocking=False))
    print(s.acquire(timeout=0.0))
    print(s.acquire(timeout=0.0))

    auto c = threading.Condition(lock=l)
    with l:
        c.notify_all()
        print(c.wait(timeout=0.0))
    print(l.locked())
    auto recursive = threading.Condition(r)
    with r:
        with recursive:
            print(recursive.wait_for(lambda: True, timeout=0.0))
            print(recursive.wait_for(lambda: False, timeout=0.0))

    Atomic[int64] failures = Atomic(0)
    try:
        l.acquire(blocking=False, timeout=0.0)
    except ValueError as error:
        failures.add(1)
    try:
        s.acquire(blocking=False, timeout=-1.0)
    except ValueError as error:
        failures.add(1)
    try:
        s.release(0)
    except ValueError as error:
        failures.add(1)
    print(failures.load())

def observe_thread(Thread t, Event ready, Event done, Atomic[int64] checks):
    auto current = threading.current_thread()
    if current.name == t.name and current.ident.unwrap() == threading.get_ident():
        checks.add(1)
    if current.native_id.unwrap() == threading.get_native_id():
        checks.add(1)
    ready.set()
    done.wait()

def thread_attributes():
    auto main_thread = threading.main_thread()
    print(main_thread.name)
    print(main_thread.ident.unwrap() == threading.get_ident())
    print(main_thread.native_id.unwrap() == threading.get_native_id())
    auto ready = threading.Event()
    auto done = threading.Event()
    Atomic[int64] checks = Atomic(0)
    list[Thread] threads = []
    auto t = threading.Thread(
        name="worker",
        target=lambda: observe_thread(threads[0], ready, done, checks),
    )
    threads.append(t)
    print(t.ident.is_none())
    print(t.native_id.is_none())
    t.name = "renamed"
    t.daemon = True
    print(t.daemon)
    print(t.name)
    t.start()
    ready.wait()
    try:
        t.daemon = False
    except RuntimeError as error:
        checks.add(1)
    bool found = False
    for item in threading.enumerate():
        if item.name == "renamed":
            found = True
    print(found)
    print(threading.active_count() == len(threading.enumerate()))
    done.set()
    t.join()
    print(t.ident.is_some())
    print(t.native_id.is_some())
    print(checks.load())

def barrier_member(Barrier barrier, Atomic[int64] indices):
    indices.add(barrier.wait())
    indices.add(barrier.wait())

def local_member(ThreadLocal[int64] data, Atomic[int64] checks):
    if data.get().is_none():
        checks.add(1)
    data.set(900)
    if data.get().unwrap() == 900:
        checks.add(1)
    data.clear()
    if data.get().is_none():
        checks.add(1)

def barrier_failure():
    raise ValueError("barrier action failed")

def timer_action(Atomic[int64] ticks):
    ticks.add(1)

def extra_threading_classes():
    auto sem = threading.BoundedSemaphore(value=2)
    print(sem.acquire(blocking=False))
    print(sem.acquire(blocking=False))
    print(sem.acquire(blocking=False))
    sem.release(2)
    try:
        sem.release()
    except ValueError as error:
        print("bounded excess")
    print(sem.acquire(blocking=False))

    Atomic[int64] actions = Atomic(0)
    Atomic[int64] indices = Atomic(0)
    auto barrier = threading.Barrier(
        timeout=2.0,
        parties=2,
        action=lambda: timer_action(actions),
    )
    auto m = threading.Thread(target=lambda: barrier_member(barrier, indices))
    m.start()
    indices.add(barrier.wait())
    indices.add(barrier.wait())
    m.join()
    print(indices.load())
    print(actions.load())
    print(barrier.parties)
    print(barrier.n_waiting)
    print(barrier.broken)
    try:
        barrier.wait(timeout=0.0)
    except BrokenBarrierError as error:
        print("barrier timed out")
    print(barrier.broken)
    barrier.reset()
    print(barrier.broken)
    barrier.abort()
    try:
        barrier.wait()
    except RuntimeError as error:
        print("barrier aborted")

    auto action_barrier = threading.Barrier(1, action=barrier_failure)
    try:
        action_barrier.wait()
    except ValueError as error:
        print(action_barrier.broken)

    Atomic[int64] ticks = Atomic(0)
    auto timer = threading.Timer(function=lambda: timer_action(ticks), interval=0.0)
    timer.start()
    timer.join(timeout=None)
    auto cancelled = threading.Timer(2.0, lambda: timer_action(ticks))
    cancelled.cancel()
    cancelled.start()
    cancelled.join()
    print(ticks.load())

    Atomic[int64] isolation = Atomic(0)
    auto data = threading.local[int64]()
    data.set(7)
    auto other = threading.Thread(target=lambda: local_member(data, isolation))
    other.start()
    other.join()
    print(isolation.load())
    print(data.get().unwrap())
    data.clear()
    print(data.get().is_none())

# === case: threading_local_isolation ===
# Two concurrent dedicated threads write distinct values to the SAME
# threading.local[int64] and, after a rendezvous, each re-reads it. Isolation
# holds iff each thread still observes its own value (checks == 2) — pins the
# per-thread storage guarantee the single-thread local test cannot, and guards
# the thread_local_slot logical-thread selection between two live threads.
def local_writer(
    ThreadLocal[int64] data,
    int64 value,
    Event ready,
    Event go,
    Atomic[int64] checks,
):
    data.set(value)
    ready.set_()
    go.wait()
    if data.get().unwrap() == value:
        checks.add(1)

def local_isolation():
    Atomic[int64] checks = Atomic(0)
    auto data = threading.local[int64]()
    auto ready_a = threading.Event()
    auto ready_b = threading.Event()
    auto go = threading.Event()
    auto a = threading.Thread(
        target=lambda: local_writer(data, 11, ready_a, go, checks),
    )
    auto b = threading.Thread(
        target=lambda: local_writer(data, 22, ready_b, go, checks),
    )
    a.start()
    b.start()
    ready_a.wait()
    ready_b.wait()
    go.set_()
    a.join()
    b.join()
    print(checks.load())

# === case: threading_timed_expiry ===
# Force the native timer service's DEADLINE-EXPIRY path (thread_timer_main ->
# coready), which the handoff-satisfied and timeout==0.0 waits never reach (the
# latter short-circuits before a ThreadTimer is armed). Under the MAXPROCS=1 set
# in main(), a parked timed waiter frees its worker M, so the timer thread is the
# only thing that can resume it. Covers event + lock + join timeouts that truly
# elapse, plus repeated GC while a waiter is parked on a live timer; checks == 3.
def expiry_worker(Event blocked, sync.WaitGroup done, Atomic[int64] checks):
    if not blocked.wait_timeout(0.2):
        checks.add(1)
    sync.done(done)

def gate_wait(Event gate):
    gate.wait()

def timed_expiry():
    Atomic[int64] checks = Atomic(0)
    auto blocked = threading.Event()
    auto done = sync.waitgroup()
    sync.add(done, 1)
    spawn expiry_worker(blocked, done, checks)
    for i in range(0, 3):
        gc.collect()
    sync.wait(done)
    auto lock = threading.Lock()
    lock.acquire()
    if not lock.acquire_timeout(0.1):
        checks.add(1)
    lock.release()
    auto gate = threading.Event()
    auto live = threading.Thread(target=lambda: gate_wait(gate))
    live.start()
    if not live.join_timeout(0.1):
        checks.add(1)
    gate.set_()
    live.join()
    print(checks.load())

def main():
    os.setenv("MAXPROCS", "1")
    print("== case: threading_attributes ==")
    thread_attributes()
    print("== case: threading_counter ==")
    c0_main()
    print("== case: threading_daemon ==")
    c1_main()
    print("== case: threading_event ==")
    c2_main()
    print("== case: threading_extra_classes ==")
    extra_threading_classes()
    print("== case: threading_lifecycle ==")
    lifecycle()
    print("== case: threading_local_isolation ==")
    local_isolation()
    print("== case: threading_misuse ==")
    primitive_misuse()
    print("== case: threading_primitives ==")
    c3_main()
    print("== case: threading_signatures ==")
    signature_parity()
    print("== case: threading_timed_expiry ==")
    timed_expiry()
    print("== case: threading_timeouts ==")
    timed_waits()
