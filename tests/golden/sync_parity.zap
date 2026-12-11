import sync
import threading
import queue

def fail_once():
    raise ValueError("initializer failed")

def init_once(Atomic[int64] count):
    count.add(1)

def retry_raw_once(sync.Once once, sync.Event attempting, Atomic[int64] finished):
    attempting.set()
    if not sync.once_begin(once):
        raise RuntimeError("aborted Once was reported complete")
    sync.once_end(once)
    finished.add(1)

def check_raw_once_abort():
    auto once = sync.once()
    auto attempting = sync.event()
    auto finished = Atomic[int64](0)
    scope(timeout=3000, grace=3000):
        if not sync.once_begin(once):
            raise RuntimeError("fresh Once was reported complete")
        spawn retry_raw_once(once, attempting, finished)
        try:
            try:
                attempting.wait()
                fail_once()
            except BaseException:
                sync.once_abort(once)
                raise
        except ValueError:
            pass
    if finished.load() != 1 or sync.once_begin(once):
        raise RuntimeError("another waiter did not finish the aborted Once")

def check_waitgroup_and_once():
    auto wg = sync.waitgroup()
    uint8 initial = 1
    auto permits = sync.semaphore(initial)
    if not sync.sem_acquire_timeout(permits, 0):
        raise RuntimeError("unsigned semaphore count did not reach the runtime")
    try:
        sync.done(wg)
        raise RuntimeError("accepted underflow")
    except ValueError:
        pass
    sync.wait(wg)
    sync.add(wg, 1)
    try:
        sync.add(wg, -2)
        raise RuntimeError("accepted underflow with work pending")
    except ValueError:
        pass
    sync.done(wg)
    sync.wait(wg)

    sync.add(wg, 9223372036854775807)
    try:
        sync.add(wg, 1)
        raise RuntimeError("accepted overflow")
    except OverflowError:
        pass
    sync.add(wg, -9223372036854775807)
    sync.wait(wg)

    auto once = sync.once()
    try:
        sync.once_end(once)
        raise ValueError("accepted completion without ownership")
    except RuntimeError:
        pass
    try:
        sync.once_do(once, fail_once)
        raise RuntimeError("lost initializer failure")
    except ValueError:
        pass
    auto count = Atomic[int64](0)
    sync.once_do(once, lambda: init_once(count))
    sync.once_do(once, fail_once)
    if count.load() != 1:
        raise RuntimeError("initializer did not succeed exactly once")

    auto recursive = sync.once()
    if not sync.once_begin(recursive):
        raise ValueError("fresh Once was already done")
    try:
        sync.once_begin(recursive)
        raise ValueError("allowed a recursive initializer")
    except RuntimeError:
        pass
    sync.once_abort(recursive)
    if not sync.once_begin(recursive):
        raise ValueError("abort did not allow retry")
    sync.once_end(recursive)
    if sync.once_begin(recursive):
        raise ValueError("completed Once allowed another initializer")
    check_raw_once_abort()
    print("WaitGroup and Once")

def main():
    check_waitgroup_and_once()
    check_cancelled_waits()
    check_cancelled_other_primitives()
    check_objects(SyncHolder(ready=sync.Event(), done=sync.WaitGroup()))
    check_rwmutex()
    check_queues()

def check_cancelled_wait(int64 which, Atomic[int64] cancelled):
    auto mutex = sync.mutex()
    auto wg = sync.waitgroup()
    auto event = sync.event()
    auto sem = sync.semaphore(0)
    auto cond = sync.condition()
    sync.lock(mutex)
    sync.add(wg, 1)
    sync.cond_acquire(cond)
    sync.cond_acquire(cond)
    try:
        scope(timeout=30, grace=3000):
            if which == 0:
                sync.lock(mutex)
            elif which == 1:
                sync.wait(wg)
            elif which == 2:
                sync.event_wait(event)
            elif which == 3:
                sync.sem_acquire_timeout(sem, 60)
            elif which == 4:
                sync.cond_wait(cond)
            else:
                sync.event_wait_timeout(event, 60)
            raise RuntimeError("wait returned without cancellation")
    except ScopeTimeout:
        cancelled.add(1)
    finally:
        # Condition.wait must restore both levels before unwinding.
        sync.cond_release(cond)
        sync.cond_release(cond)
        sync.unlock(mutex)
        sync.done(wg)
    if not sync.trylock(mutex):
        raise RuntimeError("a cancelled waiter kept the lock")
    sync.unlock(mutex)
    sync.sem_release(sem)
    if not sync.sem_acquire_timeout(sem, 0):
        raise RuntimeError("a cancelled waiter consumed a permit")
    sync.event_set(event)
    sync.event_wait(event)

def cancelled_sibling(sync.Event event, sync.Event ready, Atomic[int64] cleaned):
    try:
        sync.event_set(ready)
        sync.event_wait(event)
    finally:
        cleaned.add(1)

def fail_sibling(sync.Event ready):
    sync.event_wait(ready)
    raise ValueError("sibling failed")

def check_cancelled_waits():
    auto cancelled = Atomic[int64](0)
    scope:
        for which in range(6):
            spawn check_cancelled_wait(which, cancelled)
    if cancelled.load() != 6:
        raise RuntimeError("deadline failed to cancel a synchronization wait")

    auto ready = sync.event()
    auto cleaned = Atomic[int64](0)
    try:
        scope:
            spawn cancelled_sibling(sync.event(), ready, cleaned)
            spawn fail_sibling(ready)
    except ValueError:
        pass
    if cleaned.load() != 1:
        raise RuntimeError("sibling failure did not unwind the parked waiter")
    print("Cancellation")

sync.Mutex global_lock = sync.Mutex()

struct SyncHolder:
    sync.Event ready
    sync.WaitGroup done

def check_objects(SyncHolder holder):
    try:
        with global_lock:
            if global_lock.acquire(blocking=False):
                raise ValueError("non-reentrant lock was acquired twice")
            raise RuntimeError("leave through with")
    except RuntimeError:
        pass
    if global_lock.locked():
        raise ValueError("with failed to release mutex")
    auto rlock = sync.RLock()
    with rlock:
        with rlock:
            if not rlock.locked():
                raise RuntimeError("reentrant lock is not held")
    if rlock.locked():
        raise RuntimeError("reentrant guard retained depth")

    auto group = holder.done
    try:
        with group.tracked():
            if group.wait(timeout=0.0):
                raise ValueError("tracking did not increment the group")
            raise RuntimeError("leave through tracking guard")
    except RuntimeError:
        pass
    if not group.wait_timeout(0.0):
        raise RuntimeError("tracking guard did not decrement the group")

    auto sem = sync.Semaphore(value=0)
    if sem.acquire(blocking=False):
        raise ValueError("empty semaphore acquired")
    sem.release(n=2)
    with sem:
        if not sem.acquire(blocking=False):
            raise RuntimeError("lost second permit")
    if not sem.acquire(timeout=0.0):
        raise RuntimeError("with failed to release permit")

    auto cond = sync.Condition()
    with cond:
        if cond.wait(timeout=0.0):
            raise RuntimeError("unexpected condition notification")
        cond.notify(n=1)

    holder.ready.set()
    if not holder.ready.wait(timeout=0.0):
        raise RuntimeError("set event was not ready")
    auto count = sync.Atomic[int64](0)
    sync.Once().do(init=lambda: init_once(count))
    if count.load() != 1:
        raise RuntimeError("Once method did not initialize")
    print("Object API")

def overlapping_reader(sync.RWMutex rw, channel[int64] entered, sync.Event leave):
    with rw.rlock():
        entered <- 1
        leave.wait()

def exclusive_writer(sync.RWMutex rw, Atomic[int64] written):
    with rw.wlock():
        written.add(1)

def cancelled_writer(sync.RWMutex rw, Atomic[int64] cancelled):
    try:
        scope(timeout=25, grace=3000):
            rw.acquire_write()
            rw.release_write()
            raise RuntimeError("writer acquired during a read lock")
    except ScopeTimeout:
        cancelled.add(1)

def cancelled_reader(sync.RWMutex rw):
    with rw.wlock():
        try:
            scope(timeout=25, grace=3000):
                with rw.rlock():
                    raise RuntimeError("reader acquired during a write lock")
        except ScopeTimeout:
            pass
    # A stale read handoff would keep this writer waiting.
    with rw.wlock():
        pass

def check_rwmutex():
    auto rw = sync.RWMutex()
    auto entered = channel[int64](2)
    auto leave = sync.Event()
    auto written = Atomic[int64](0)
    auto cancelled = Atomic[int64](0)
    scope(timeout=3000, grace=3000):
        spawn overlapping_reader(rw, entered, leave)
        spawn overlapping_reader(rw, entered, leave)
        auto first = <-entered
        auto second = <-entered
        scope:
            spawn cancelled_writer(rw, cancelled)
        spawn exclusive_writer(rw, written)
        leave.set()
    if cancelled.load() != 1 or written.load() != 1:
        raise RuntimeError("cancelled writer blocked subsequent progress")
    for mode in range(2):
        try:
            if mode == 0:
                rw.release_read()
            else:
                rw.release_write()
            raise ValueError("released an unheld RWMutex")
        except RuntimeError:
            pass
    try:
        with rw.wlock():
            raise ValueError("writer unwind")
    except ValueError:
        pass
    with rw.rlock():
        pass
    scope(timeout=3000, grace=3000):
        spawn cancelled_reader(rw)
    print("RWMutex")

def queue_producer(queue.BlockingQueue[int64] q, int64 start):
    for i in range(20):
        q.put(start + i)

def queue_consumer(queue.BlockingQueue[int64] q, Atomic[int64] sum):
    for i in range(20):
        sum.add(q.get())
        q.task_done()

def queue_timeout_waiter(queue.BlockingQueue[int64] q, Atomic[int64] clean):
    try:
        scope(timeout=25, grace=3000):
            q.get(timeout=60.0)
            raise RuntimeError("empty queue returned an item")
    except ScopeTimeout:
        clean.add(1)

def check_queues():
    auto fifo = queue.Queue[int64](maxsize=1)
    if not fifo.empty() or fifo.full() or fifo.qsize() != 0:
        raise RuntimeError("incorrect initial queue state")
    try:
        fifo.get_nowait()
        raise RuntimeError("get_nowait succeeded on an empty queue")
    except queue.Empty:
        pass
    try:
        fifo.task_done()
        raise RuntimeError("task_done accepted with no tasks")
    except ValueError:
        pass
    fifo.put(item=10)
    if fifo.empty() or not fifo.full() or fifo.qsize() != 1:
        raise RuntimeError("incorrect full queue state")
    try:
        fifo.put(99, timeout=0.0)
        raise RuntimeError("put succeeded on a full queue")
    except queue.Full:
        pass
    if fifo.get(block=False) != 10:
        raise RuntimeError("FIFO lost the first item")
    fifo.task_done()
    auto clean = Atomic[int64](0)
    scope:
        spawn queue_timeout_waiter(fifo, clean)
    if clean.load() != 1:
        raise RuntimeError("queue wait did not unwind")
    auto sum = Atomic[int64](0)
    scope(timeout=3000, grace=3000):
        spawn queue_producer(fifo, 0)
        spawn queue_consumer(fifo, sum)
        spawn queue_producer(fifo, 20)
        spawn queue_consumer(fifo, sum)
    fifo.join()
    if sum.load() != 780:
        raise RuntimeError("bounded MPMC FIFO lost work")

    auto stack = queue.LifoQueue[str]()
    stack.put_nowait("a")
    stack.put_nowait("b")
    if stack.get() != "b" or stack.get() != "a":
        raise RuntimeError("LIFO order is wrong")
    stack.task_done()
    stack.task_done()
    stack.join()
    auto priority = queue.PriorityQueue[int64, str]()
    priority.put((3, "a"))
    priority.put((1, "c"))
    priority.put((1, "b"))
    if priority.get() != (1, "b") or priority.get() != (1, "c"):
        raise RuntimeError("priority order is wrong")
    priority.task_done()
    priority.task_done()
    priority.shutdown()
    if priority.get() != (3, "a"):
        raise RuntimeError("graceful shutdown discarded buffered work")
    priority.task_done()
    priority.join()
    try:
        priority.get()
        raise RuntimeError("shutdown queue allowed a receive")
    except queue.ShutDown:
        pass
    try:
        priority.put((0, "d"))
        raise RuntimeError("shutdown queue allowed a send")
    except queue.ShutDown:
        pass

    auto simple = queue.SimpleQueue[int64]()
    simple.put(1)
    simple.put(2)
    if simple.get() != 1 or simple.get() != 2:
        raise RuntimeError("unbounded FIFO order is wrong")
    simple.shutdown(immediate=True)
    simple.task_done()
    simple.task_done()
    simple.join()
    print("Queues")

def hold_resources(
    sync.RLock lock,
    sync.Once once,
    sync.Event ready,
    sync.Event release,
):
    with lock:
        if not sync.once_begin(once):
            raise RuntimeError("fresh Once was owned")
        ready.set()
        release.wait()
        sync.once_end(once)

def wait_for_finish(sync.Event finish):
    finish.wait()

def check_cancelled_owners():
    auto lock = sync.RLock()
    auto once = sync.Once()
    auto ready = sync.Event()
    auto release = sync.Event()
    scope:
        spawn hold_resources(lock, once, ready, release)
        ready.wait()
        try:
            sync.once_end(once)
            raise ValueError("non-owner completed Once")
        except RuntimeError:
            pass
        for timeout in [-1.0, 60.0]:
            try:
                scope(timeout=25, grace=3000):
                    lock.acquire(timeout=timeout)
                    raise ValueError("RLock acquire returned without cancellation")
            except ScopeTimeout:
                pass
        try:
            scope(timeout=25, grace=3000):
                sync.once_begin(once)
                raise ValueError("Once returned while initializing")
        except ScopeTimeout:
            pass
        release.set()
    with lock:
        pass
    if sync.once_begin(once):
        raise RuntimeError("cancelling a waiter reopened Once")

    auto finish = sync.Event()
    auto worker = threading.Thread(target=lambda: wait_for_finish(finish))
    worker.start()
    try:
        scope(timeout=25, grace=3000):
            worker.join()
            raise ValueError("joined an unfinished thread")
    except ScopeTimeout:
        pass
    finally:
        finish.set()
    worker.join()

def check_cancelled_other_primitives():
    scope:
        spawn check_cancelled_owners()
