import sync
import threading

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

def main():
    list[int64] m = [0]
    list[int64] r = [0]
    list[int64] e = [0]
    list[int64] s = [0]
    list[int64] c = [0]
    auto mutex = sync.mutex()
    auto rlock = sync.rlock()
    auto event = sync.event()
    auto sem = sync.semaphore(0)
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
        spawn cond_write(cond, c)
        spawn cond_read(cond, c)
        spawn thread_join()
    print(m[0] + r[0] + e[0] + s[0] + c[0])
