# Threading compatibility

## Construction and lifecycle

`threading.Thread(target=…, daemon=False)` takes named arguments. The target is
a zero-parameter callback returning `None`. Capture its inputs in a closure.
The `threading` constructors initialize the handles of their prelude wrappers.
Qualified construction diagnoses a local declaration that shadows its wrapper.

A thread can be started once. Either join form raises `RuntimeError` before
start and from the target itself. Joining a finished thread can be repeated.
Non-daemon threads keep the program alive until completion.

An uncaught exception in the target follows Zap's detached-coroutine policy
(D-0044) and terminates the program. Handle recoverable exceptions inside the
target. Python reports them through `threading.excepthook` and keeps running.

## Synchronization errors

`Lock.release()` raises `RuntimeError` when unlocked. Any caller may release a
held plain lock. The low-level `sync.unlock` retains its idempotent behavior.
`RLock.release()` and `sync.rlock_unlock` raise `RuntimeError` unless the caller
owns the lock. Default conditions are reentrant. Release, wait and notification
require ownership on both the `threading` and `sync` surfaces. Waiting gives up
all recursive acquisitions and restores their depth before returning.
Both semaphore constructors raise `ValueError` for negative counts.

## Timed waits

Timed waits park the coroutine, allowing another coroutine to run even at
`MAXPROCS=1`. Wakeup and expiry arbitrate before transferring a permit or
lock. This applies to the existing `threading` and `sync` timeout functions.
Timeouts are seconds. NaN raises `ValueError`. Infinite timeouts and positive
values above `threading.TIMEOUT_MAX` raise `OverflowError`. The plain lock
accepts `-1` as unbounded and rejects other negative timeouts. A negative join,
event or semaphore timeout polls immediately.
