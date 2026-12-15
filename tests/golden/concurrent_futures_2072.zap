# concurrent.futures surface (#2072-#2076, epic #2068). Ordering is made
# deterministic with channel "gates": a task blocks until the test releases it,
# so "running", "pending" and completion order never depend on timing.
import concurrent
import time

def square(int64 x) -> int64:
    return x * x

def side():
    print("side ran")

def boom() -> int64:
    raise ValueError("boom")

# Block until released, then return `v`.
def gated(channel[int64] gate, int64 v) -> int64:
    int64 ignored = <-gate
    return v + ignored * 0

def wait_running(concurrent.Future[int64] f):
    while not f.running():
        time.sleep(0.001)

def quiet():
    pass

def init_fail():
    raise RuntimeError("init failed")

def section(str name):
    print(f"== {name} ==")

def main():
    # ---------------- #2072: executor, submit, result ----------------
    section("submit")
    concurrent.ThreadPoolExecutor ex = concurrent.ThreadPoolExecutor(max_workers=2)
    concurrent.Future[int64] f = ex.submit(lambda: square(7))
    print(f.result())
    print(f.result())
    concurrent.Future[None] u = ex.submit(side)
    print(u.result())
    # result() from several coroutines
    channel[int64] outs = channel[int64](3)
    concurrent.Future[int64] shared = ex.submit(lambda: square(5))
    for i in range(3):
        spawn outs_send(outs, shared)
    print(<-outs + <-outs + <-outs)

    section("bounded workers")
    channel[int64] gate = channel[int64](4)
    list[concurrent.Future[int64]] gs = []
    for i in range(4):
        gs.append(ex.submit(lambda: gated(gate, i)))
    wait_running(gs[0])
    wait_running(gs[1])
    time.sleep(0.02)
    int64 running = 0
    for g in gs:
        if g.running():
            running += 1
    print("running", running)
    print("pending", not gs[2].running() and not gs[2].done(), not gs[3].running())

    section("timeout")
    try:
        gs[0].result(timeout=0.02)
    except TimeoutError:
        print("TimeoutError; still running", gs[0].running())
    for i in range(4):
        gate <- 1
    list[int64] got = []
    for g in gs:
        got.append(g.result(timeout=5.0))
    print(got)

    section("failure")
    concurrent.Future[int64] bad = ex.submit(boom)
    concurrent.Future[int64] good = ex.submit(lambda: square(3))
    try:
        bad.result()
    except ValueError as e:
        print("ValueError", e)
    print(good.result())
    scope:
        spawn quiet()
        concurrent.Future[int64] in_scope = ex.submit(boom)
        try:
            in_scope.result()
        except ValueError:
            print("scope not cancelled")

    section("max_workers")
    try:
        auto zero = concurrent.ThreadPoolExecutor(max_workers=0)
    except ValueError as e:
        print("ValueError", e)
    concurrent.ThreadPoolExecutor dflt = concurrent.ThreadPoolExecutor()
    print(dflt.submit(lambda: "default ok").result())
    dflt.shutdown()

    # ---------------- #2073: state, cancel, callbacks, types ----------------
    section("cancel")
    concurrent.ThreadPoolExecutor one = concurrent.ThreadPoolExecutor(max_workers=1)
    channel[int64] g2 = channel[int64](2)
    concurrent.Future[int64] a = one.submit(lambda: gated(g2, 10))
    concurrent.Future[int64] b = one.submit(lambda: gated(g2, 20))
    wait_running(a)
    print(a.cancel(), b.cancel())
    print(b.cancelled(), b.done(), b.cancel())
    try:
        b.result()
    except concurrent.CancelledError:
        print("result: CancelledError")
    try:
        b.exception()
    except concurrent.CancelledError:
        print("exception: CancelledError")
    g2 <- 1
    print(a.result(), a.done(), a.cancelled(), a.running())

    section("exception()")
    concurrent.Future[int64] ok = one.submit(lambda: 1)
    print(ok.exception().is_none())
    concurrent.Future[int64] err = one.submit(boom)
    Optional[Exception] e1 = err.exception()
    print(isinstance(e1.unwrap(), ValueError), e1.unwrap())
    concurrent.Future[int64] slow = one.submit(lambda: gated(g2, 1))
    try:
        slow.exception(timeout=0.02)
    except TimeoutError:
        print("exception(timeout): TimeoutError")
    g2 <- 1
    print(slow.result())

    section("callbacks")
    concurrent.Future[str] m = concurrent.Future[str]()
    m.add_done_callback(lambda fut: print("cb1", fut.result()))
    m.add_done_callback(lambda fut: print(fut.result() + str(boom())))
    m.add_done_callback(lambda fut: print("cb3", fut.done()))
    print(m.set_running_or_notify_cancel(), m.running())
    m.set_result("x")
    m.add_done_callback(lambda fut: print("late cb", fut.result()))
    try:
        m.set_result("y")
    except concurrent.InvalidStateError:
        print("InvalidStateError")
    try:
        m.set_exception(ValueError("z"))
    except concurrent.InvalidStateError:
        print("InvalidStateError")
    print(m.result())
    concurrent.Future[int64] me = concurrent.Future[int64]()
    me.set_exception(KeyError("k"))
    try:
        me.result()
    except KeyError as k:
        print("KeyError", k)
    concurrent.Future[int64] mc = concurrent.Future[int64]()
    print(mc.cancel(), mc.set_running_or_notify_cancel())
    try:
        mc.set_result(1)
    except concurrent.InvalidStateError:
        print("InvalidStateError on cancelled")

    section("broken")
    concurrent.ThreadPoolExecutor broken = concurrent.ThreadPoolExecutor(
        max_workers=1,
        initializer=init_fail,
    )
    concurrent.Future[int64] bf = broken.submit(lambda: 1)
    try:
        bf.result(timeout=5.0)
    except concurrent.BrokenThreadPool:
        print("BrokenThreadPool")
    try:
        broken.submit(lambda: 2)
    except concurrent.BrokenExecutor:
        print("submit: BrokenExecutor")
    except RuntimeError:
        print("submit: RuntimeError")

    # ---------------- #2074: shutdown and with ----------------
    section("shutdown")
    channel[int64] g3 = channel[int64](2)
    concurrent.Future[int64] r1 = one.submit(lambda: gated(g3, 7))
    concurrent.Future[int64] r2 = one.submit(lambda: gated(g3, 8))
    wait_running(r1)
    one.shutdown(wait=False, cancel_futures=True)
    g3 <- 1
    print(r1.result(), r2.cancelled())
    try:
        one.submit(lambda: 1)
    except RuntimeError as e:
        print("RuntimeError", e)
    one.shutdown()
    print("second shutdown ok")

    section("with")
    list[concurrent.Future[int64]] kept = []
    with concurrent.ThreadPoolExecutor(max_workers=2) as w:
        for i in range(3):
            kept.append(w.submit(lambda: square(i + 1)))
        kept.append(w.submit(boom))
    print(kept[0].done(), kept[1].done(), kept[2].done(), kept[3].done())
    print(kept[0].result(), kept[1].result(), kept[2].result())
    try:
        with concurrent.ThreadPoolExecutor(max_workers=1) as w2:
            kept.append(w2.submit(lambda: square(9)))
            raise KeyError("block failed")
    except KeyError as e:
        print("block error propagates", e, kept[4].done(), kept[4].result())

    # ---------------- #2075: map ----------------
    section("map")
    concurrent.ThreadPoolExecutor mx = concurrent.ThreadPoolExecutor(max_workers=4)
    print(list(mx.map(square, [1, 2, 3, 4])))
    for s in mx.map(lambda x: "v" + str(x), [3, 1, 2]):
        print(s)
    print(list(mx.map(square, [])))
    auto it = mx.map(lambda x: 10 // x, [1, 0, 2])
    print(next(it))
    try:
        next(it)
    except ZeroDivisionError:
        print("ZeroDivisionError at position 2")
    channel[int64] g4 = channel[int64](1)
    auto slow_map = mx.map(lambda x: gated(g4, x), [1], timeout=0.02)
    try:
        print(next(slow_map))
    except TimeoutError:
        print("map: TimeoutError")
    g4 <- 1

    # ---------------- #2076: wait and as_completed ----------------
    section("as_completed")
    channel[int64] ga = channel[int64](1)
    channel[int64] gb = channel[int64](1)
    concurrent.Future[int64] fa = mx.submit(lambda: gated(ga, 1))
    concurrent.Future[int64] fb = mx.submit(lambda: gated(gb, 2))
    concurrent.Future[int64] fdone = mx.submit(lambda: 3)
    fdone.result()
    list[int64] order = []
    auto ac = concurrent.as_completed([fa, fb, fdone, fb])
    order.append(next(ac).result())
    gb <- 1
    order.append(next(ac).result())
    ga <- 1
    order.append(next(ac).result())
    try:
        next(ac)
    except StopIteration:
        order.append(0)
    print(order)
    list[concurrent.Future[int64]] none_given = []
    print(len(list(concurrent.as_completed(none_given))))
    channel[int64] gc = channel[int64](1)
    concurrent.Future[int64] never = mx.submit(lambda: gated(gc, 1))
    try:
        for x in concurrent.as_completed([never], timeout=0.02):
            print(x.result())
    except TimeoutError as e:
        print("TimeoutError", e)

    section("wait")
    auto all = concurrent.wait([fa, fb, fa])
    print(len(all[0]), len(all[1]))
    auto first = concurrent.wait([never, fa], return_when=concurrent.FIRST_COMPLETED)
    print(len(first[0]), len(first[1]))
    concurrent.Future[int64] failed = mx.submit(boom)
    auto fe = concurrent.wait([never, failed], return_when=concurrent.FIRST_EXCEPTION)
    print(len(fe[0]), len(fe[1]), fe[0][0] is failed)
    auto fe_all = concurrent.wait([fa, fb], return_when=concurrent.FIRST_EXCEPTION)
    print(len(fe_all[0]), len(fe_all[1]))
    auto timed = concurrent.wait([never, fa], timeout=0.02)
    print(len(timed[0]), len(timed[1]), timed[1][0] is never)
    gc <- 1
    print(never.result())
    mx.shutdown()
    ex.shutdown()

def outs_send(channel[int64] outs, concurrent.Future[int64] f):
    outs <- f.result()
