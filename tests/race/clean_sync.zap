import queue
import sync
import threading
import time

def mutex_work(sync.Mutex lock, list[int64] values, bool timed):
    if timed:
        if not sync.lock_timeout(lock, 30):
            raise RuntimeError("mutex wait timed out")
    else:
        while not sync.trylock(lock):
            checkpoint()
    values[0] = values[0] + 1
    sync.unlock(lock)

def rlock_work(sync.RLock lock, list[int64] values):
    sync.rlock_lock(lock)
    if not sync.rlock_trylock(lock):
        raise RuntimeError("reentrant acquisition failed")
    values[0] = values[0] + 1
    sync.rlock_unlock(lock)
    sync.rlock_unlock(lock)

def event_write(sync.Event event, list[int64] values):
    values[0] = 1
    sync.event_set(event)

def event_read(sync.Event event, list[int64] values):
    if not sync.event_wait_timeout(event, 30) or values[0] != 1:
        raise RuntimeError("event failed")

def sem_write(sync.Semaphore sem, list[int64] values):
    values[0] = 1
    sync.sem_release(sem)

def sem_read(sync.Semaphore sem, list[int64] values):
    sync.sem_acquire(sem)
    if values[0] != 1:
        raise RuntimeError("semaphore failed")

# Publish while the initial permit is still in the FIFO. Observing the
# event flag lets the reader wait for that schedule without acquiring an
# unrelated happens-before edge.
def sem_publish_mixed(sync.Semaphore sem, list[int64] values, sync.Event published):
    values[0] = 1
    sem.release(n=2)
    published.set()

def sem_consume_mixed(sync.Semaphore sem, list[int64] values, sync.Event published):
    while not published.is_set():
        time.sleep_for(time.millis(1))
    sync.sem_acquire(sem)  # initial permit carries no clock
    if not sync.sem_acquire_timeout(sem, 0.0) or values[0] != 1:
        raise RuntimeError("mixed semaphore lost the buffered release")
    sync.sem_acquire(sem)
    if values[0] != 1 or sync.sem_acquire_timeout(sem, 0.0):
        raise RuntimeError("mixed semaphore did not deliver exactly three permits")

def cond_write(sync.Condition cond, list[int64] values):
    sync.cond_acquire(cond)
    values[0] = 1
    sync.cond_notify(cond, 1)
    sync.cond_release(cond)

def cond_read(sync.Condition cond, list[int64] values):
    sync.cond_acquire(cond)
    while values[0] == 0:
        sync.cond_wait(cond)
    sync.cond_release(cond)

def write_thread_value(list[int64] values):
    values[0] = 1

def thread_join():
    list[int64] values = [0]
    auto worker = threading.Thread(target=lambda: write_thread_value(values))
    worker.start()
    if not worker.join_timeout(30.0) or values[0] != 1:
        raise RuntimeError("thread join failed")
    worker.join()

def queue_write(queue.BlockingQueue[int64] q, list[int64] values):
    values[0] = 1
    q.put(1)

def queue_read(queue.BlockingQueue[int64] q, list[int64] values):
    auto sent = q.get()
    if values[0] != sent:
        raise RuntimeError("queue failed to publish writes")
    q.task_done()

def rw_write(sync.RWMutex lock, list[int64] values):
    with lock.wlock():
        values[0] = values[0] + 1

def rw_read(sync.RWMutex lock, list[int64] values):
    with lock.rlock():
        auto count = values[0]
        if count < 0:
            raise RuntimeError("RWMutex read invalid data")

def main():
    list[int64] m = [0]
    list[int64] r = [0]
    list[int64] e = [0]
    list[int64] s = [0]
    list[int64] mixed = [0]
    list[int64] c = [0]
    list[int64] q_data = [0]
    list[int64] rw_data = [0]
    auto messages = queue.Queue[int64](maxsize=1)
    auto rw = sync.RWMutex()
    auto mutex = sync.mutex()
    auto rlock = sync.rlock()
    auto event = sync.event()
    auto sem = sync.semaphore(0)
    auto mixed_sem = sync.semaphore(1)
    auto published = sync.event()
    auto cond = sync.condition()
    scope:
        spawn mutex_work(mutex, m, False)
        spawn mutex_work(mutex, m, True)
        spawn rlock_work(rlock, r)
        spawn rlock_work(rlock, r)
        spawn event_write(event, e)
        spawn event_read(event, e)
        spawn sem_write(sem, s)
        spawn sem_read(sem, s)
        spawn sem_publish_mixed(mixed_sem, mixed, published)
        spawn sem_consume_mixed(mixed_sem, mixed, published)
        spawn cond_write(cond, c)
        spawn cond_read(cond, c)
        spawn thread_join()
        spawn queue_read(messages, q_data)
        spawn queue_write(messages, q_data)
        spawn rw_read(rw, rw_data)
        spawn rw_write(rw, rw_data)
    print(m[0] + r[0] + e[0] + s[0] + mixed[0] + c[0] + q_data[0] + rw_data[0])
