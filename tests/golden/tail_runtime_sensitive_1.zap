# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import time

# === case: atomicarray_cas_stress ===
# AtomicArray[int64] under real concurrent CAS contention (#844). Four coroutines
# each perform `iters` compare-and-swap increments on ONE shared slot, retrying
# on a losing CAS (the canonical lock-free increment loop). The shared array is a
# heap reference passed to every worker, so all four hammer the same cell across
# cores. A single lost or duplicated update changes the total, so the exact
# `n * iters` proves the seq_cst CAS is indivisible under both collectors and the
# preemptive scheduler. No heap-byte assertions (the house rule for GC goldens).

def worker(AtomicArray[int64] a, sync.WaitGroup wg, int64 iters):
    for i in range(0, iters):
        auto done = False
        while not done:
            auto cur = a.load(0)
            done = a.compare_and_swap(0, cur, cur + 1)
    sync.done(wg)

def c0_main():
    AtomicArray[int64] a = AtomicArray[int64](1)
    auto wg = sync.waitgroup()
    auto n = 4
    auto iters = 25000
    for k in range(0, n):
        sync.add(wg, 1)
        spawn worker(a, wg, iters)
    sync.wait(wg)
    print(a.load(0))  # 100000

# === case: coroutine_switch_gc_stress ===
# Golden fixture: coroutine context switches racing a stop-the-world collection
# (I#885, gc-boehm).
#
# Under the Boehm collector a stopped thread's stack is scanned as
# `[sp, stack_end)`. The scheduler used to move `stack_end` to the coroutine's
# stack top BEFORE the context switch that moves `sp` there (and back to the
# native stack AFTER switching back), so a stop-the-world landing in either gap
# saw `sp` on one stack and `stack_end` on the other: Boehm scanned a multi-MB
# range spanning unrelated mappings, and a mark thread SIGSEGV-ed in an unmapped
# hole. A program that switches constantly sits in that window a large fraction of
# the time, so it died ~80% of runs.
#
# Every coroutine below yields through the scheduler on EVERY loop iteration
# (`checkpoint()` is a cooperative yield = a full switch out and back in) while
# allocating, so collections are frequent and, with 16 coroutines on the
# multi-worker scheduler, almost always catch some worker mid-switch. The totals
# are order-independent, so the output is deterministic however the scheduler
# interleaves them.

def spinner(int64 n, channel[int64] done):
    list[int64] keep = [0]
    int64 i = 0
    while i < n:
        checkpoint()
        if i % 16 == 0:
            keep = [i, i + 1, i + 2, i + 3]
        i = i + 1
    done <- n + keep[0]

def c1_main():
    auto done = channel[int64](64)
    for k in range(16):
        spawn spinner(3000, done)
    int64 total = 0
    for k in range(16):
        total = total + <-done
    print("total", total)

# === case: select_enclosing_deadline_cancels ===
# Golden fixture (#1414, D-0094 the other way): when the ENCLOSING scope's
# deadline (not the inner scope's own) cancels a `select` parked in an inner
# lexical `scope` that has NO deadline of its own, the `select` must still wake at
# once, but the inner scope must propagate the cancellation as a raw `Cancelled`
# (it did not time out) — only the OUTER scope, whose deadline fired, re-labels it
# `ScopeTimeout` to its caller. This is the complement of
# `select_scope_deadline_wakes` and pins both halves of the D-0094 rule for a
# parked `select`:
#   * a scope's OWN deadline  -> ScopeTimeout   (that fixture)
#   * an enclosing deadline   -> Cancelled      (this fixture)
# The #1414 fix binds the select's per-case waiters to the innermost lexical
# scope; this fixture proves that binding is still a DESCENDANT of every enclosing
# scope, so an outer deadline reaches it, and that the inner scope does not
# spuriously claim the timeout. `grace` is wide so the woken child drains
# cooperatively (its `finally` runs) rather than being severed. The channel is
# never sent to, so a missed wake blocks forever. Repeated for interleaving
# robustness.

def child(
    channel[int64] ch,
    Atomic[int64] cancelled,
    Atomic[int64] mislabelled,
    Atomic[int64] cleaned,
):
    try:
        scope:  # inner lexical scope, NO deadline of its own
            try:
                select:
                    case v = <-ch:
                        mislabelled.add(1000)  # unreachable: nothing is sent
            finally:
                cleaned.add(1)
    except ScopeTimeout:
        # Would mean the inner scope wrongly claimed the enclosing scope's timeout.
        mislabelled.add(1)
    except Cancelled:
        cancelled.add(1)

def c2_main():
    Atomic[int64] cancelled = Atomic(0)
    Atomic[int64] mislabelled = Atomic(0)
    Atomic[int64] cleaned = Atomic(0)
    Atomic[int64] outer_timeout = Atomic(0)
    auto i = 0
    while i < 8:
        auto ch = channel[int64]()
        try:
            scope(timeout=25, grace=3000):
                spawn child(ch, cancelled, mislabelled, cleaned)
        except ScopeTimeout:
            outer_timeout.add(1)
        if cancelled.load() != i + 1:
            raise ValueError("inner select did not observe the enclosing cancellation")
        if mislabelled.load() != 0:
            raise ValueError("enclosing cancel surfaced with the wrong label")
        if cleaned.load() != i + 1:
            raise ValueError("inner body cleanup did not run exactly once")
        if outer_timeout.load() != i + 1:
            raise ValueError("the enclosing scope did not raise ScopeTimeout")
        i = i + 1
    print("enclosing deadline cancelled the parked select as Cancelled")
    print("iterations: 8")

# === case: select_scope_cancel_variants ===
# Golden fixture (#1414): the walled garden around the parked-`select`
# cancellation fix. Three shapes the one-level `select_scope_deadline_wakes`
# fixture does not cover, each asserted over several iterations:
#
#   A. THREE-DEEP lexical nesting. Only the INNERMOST scope carries the 25 ms
#      deadline; two enclosing deadline-less scopes wrap the parked `select`. The
#      select must bind to the innermost scope, wake on its deadline, surface
#      `ScopeTimeout`, and let that `ScopeTimeout` propagate out through both
#      enclosing scopes unchanged (they neither swallow nor relabel it).
#
#   B. A MULTI-CASE `select` (two receive cases plus a send case, on three
#      distinct channels, none ever ready) parked straight in a timed scope's
#      body. The deadline must wake it EXACTLY ONCE and drain all three per-case
#      waiters: the fix registers one scope-cancellation waiter per case, so a
#      double wake (claiming the select twice -> re-scheduling the same coroutine)
#      would corrupt the scheduler or crash. Exercises both the recvq and the
#      sendq cancellation paths in one select.
#
#   C. A spawned `select` parked as a SIBLING of a failing coroutine in the same
#      default-OnError.Cancel `scope`. The sibling's failure must cancel and wake
#      the parked select, which observes `Cancelled` and runs its `finally`; the
#      scope then re-raises the one real failure. Proves cancellation reaches a
#      parked select from a sibling failure, not only from a deadline.
#
# Never-delivered receives / never-drained sends mean a missed wake would trip the
# harness wall-clock timeout rather than pass.

# --- A: three-deep nesting, innermost deadline ----------------------------------
def deep_child(
    channel[int64] ch,
    Atomic[int64] caught,
    Atomic[int64] cleaned,
    Atomic[int64] woke,
):
    try:
        scope:  # L1, no deadline
            scope:  # L2, no deadline
                scope(timeout=25):  # L3, innermost, the only deadline
                    try:
                        select:
                            case v = <-ch:
                                woke.add(1)  # unreachable
                    finally:
                        cleaned.add(1)
    except ScopeTimeout:
        caught.add(1)
    except Cancelled:
        woke.add(1000)  # inner deadline must surface as ScopeTimeout, not Cancelled

# --- B: multi-case select, deadline on the spawn scope itself --------------------
def multi_waiter(
    channel[int64] a,
    channel[int64] b,
    channel[int64] c,
    Atomic[int64] cleaned,
    Atomic[int64] woke,
):
    try:
        select:
            case v = <-a:
                woke.add(1)  # unreachable: nothing is ever sent on a
            case w = <-b:
                woke.add(1)  # unreachable: nothing is ever sent on b
            case c <- 7:
                woke.add(1)  # unreachable: nobody ever receives from c
    finally:
        cleaned.add(1)

# --- C: a sibling parked on a select, cancelled by a sibling failure -------------
# The `entered` rendezvous makes `boom` raise only after `sib_select` has passed
# the barrier and is entering the `select`, so the cancel lands on the PARKED
# select (the actual bug path — `scope_request_cancel` waking it) rather than the
# pre-park guard, deterministically across iterations.
def boom(channel[int64] entered):
    auto ready = <-entered
    raise ValueError("sibling boom")

def sib_select(
    channel[int64] entered,
    channel[int64] ch,
    Atomic[int64] cancelled,
    Atomic[int64] cleaned,
):
    try:
        entered <- 1
        select:
            case v = <-ch:
                cancelled.add(1000)  # unreachable: nothing is ever sent
    except Cancelled:
        cancelled.add(1)
    finally:
        cleaned.add(1)

def c3_main():
    # A
    Atomic[int64] a_caught = Atomic(0)
    Atomic[int64] a_cleaned = Atomic(0)
    Atomic[int64] a_woke = Atomic(0)
    auto i = 0
    while i < 4:
        auto ch = channel[int64]()
        scope(timeout=3000, grace=500):
            spawn deep_child(ch, a_caught, a_cleaned, a_woke)
        if a_woke.load() != 0:
            raise ValueError("A: innermost deadline did not cancel the select cleanly")
        if a_caught.load() != i + 1 or a_cleaned.load() != i + 1:
            raise ValueError("A: three-deep nested deadline did not wake+drain once")
        i = i + 1
    print("A: innermost of three nested scopes woke the select")

    # B
    Atomic[int64] b_cleaned = Atomic(0)
    Atomic[int64] b_woke = Atomic(0)
    Atomic[int64] b_timeout = Atomic(0)
    i = 0
    while i < 4:
        auto a = channel[int64]()
        auto b = channel[int64]()
        auto c = channel[int64]()
        try:
            scope(timeout=25, grace=3000):
                spawn multi_waiter(a, b, c, b_cleaned, b_woke)
        except ScopeTimeout:
            b_timeout.add(1)
        if b_woke.load() != 0:
            raise ValueError("B: a multi-case select case fired with nothing ready")
        if b_cleaned.load() != i + 1:
            raise ValueError("B: multi-case select cleanup did not run exactly once")
        if b_timeout.load() != i + 1:
            raise ValueError("B: the scope deadline did not wake the multi-case select")
        i = i + 1
    print("B: multi-case select woken exactly once by the deadline")

    # C
    Atomic[int64] c_cancelled = Atomic(0)
    Atomic[int64] c_cleaned = Atomic(0)
    i = 0
    while i < 4:
        auto entered = channel[int64]()
        auto ch = channel[int64]()
        try:
            scope:
                spawn sib_select(entered, ch, c_cancelled, c_cleaned)
                spawn boom(entered)
        except ValueError:
            pass
        if c_cancelled.load() != i + 1:
            raise ValueError(
                "C: parked select was not cancelled by the sibling failure",
            )
        if c_cleaned.load() != i + 1:
            raise ValueError("C: parked select cleanup did not run exactly once")
        i = i + 1
    print("C: sibling failure cancelled and drained the parked select")
    print("variants: 3")

def main():
    print("== case: atomicarray_cas_stress ==")
    c0_main()
    print("== case: coroutine_switch_gc_stress ==")
    c1_main()
    print("== case: select_enclosing_deadline_cancels ==")
    c2_main()
    print("== case: select_scope_cancel_variants ==")
    c3_main()
