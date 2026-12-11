# An initial semaphore permit carries no producer's clock.
import sync

def write_then_release(sync.Semaphore sem, list[int64] data, sync.Event ready):
    data[0] = 1
    sync.sem_release(sem)
    sync.event_set(ready)

def read_initial_permit(sync.Semaphore sem, list[int64] data, sync.Event ready):
    while not sync.event_is_set(ready):
        checkpoint()
    sync.sem_acquire(sem)
    print(data[0])

def main():
    auto sem = sync.semaphore(1)
    list[int64] data = [0]
    auto ready = sync.event()
    scope:
        spawn write_then_release(sem, data, ready)
        spawn read_initial_permit(sem, data, ready)
