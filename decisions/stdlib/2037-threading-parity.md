---
title: Python-shaped threading compatibility
status: Accepted
issue: 2037
pr:
date: 2026-12-03
domain: stdlib
supersedes:
superseded-by:
---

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

## Synchronization signatures

`Lock`, `RLock`, `Condition` and `Semaphore` acquire methods return a bool.
The locks accept `blocking=True, timeout=-1.0`. Semaphores use
`blocking=True, timeout=None`. Combining nonblocking mode and a finite timeout
raises `ValueError`. `Semaphore.release(n=1)` releases several permits at once.
A condition can share an existing `Lock` or `RLock`. Its `wait` returns whether
it was notified, and `wait_for` checks a callback with a single timeout budget.
`Event.wait` accepts an optional timeout and returns whether it was signaled.
`Thread.join(timeout=None)` returns `None`. Existing `try_acquire`,
`*_timeout`, and `Event.set_()` spellings remain available.

## Thread identity

`Thread(target=…, name=…, daemon=…)` uses a `Thread-N` name when the name is
omitted or `None`. The name is writable. The daemon flag is writable before
`start()`. `ident` and `native_id` are read-only optional integers. They are
empty before start, published when the dedicated OS thread begins, and remain
available after join. `run()` invokes the target synchronously. Zap has no
Thread subclassing. Supply a closure to specialize the target.

`current_thread()` returns the current dedicated `Thread`, or the main-thread
representative from ordinary coroutines. `main_thread()` returns that same
representative. `get_ident()` returns the corresponding logical identifier.
`get_native_id()` reports the OS thread executing the caller at that instant,
which can change when a coroutine migrates. `enumerate()` and `active_count()`
include the main thread and the active dedicated threads. The main-thread
representative cannot be started or joined.

## Barrier, bounded semaphore, timer and local storage

`Barrier(parties, action=None, timeout=None)` returns an arrival index from
`wait(timeout=None)`. One participant runs the optional action before the
others leave. Timeout, abort and action failure break the current generation,
which wakes pending arrivals with `BrokenBarrierError` (a `RuntimeError`).
The participant that runs a failing action receives the original exception.
`reset()` breaks any outstanding generation and opens a new one.
`parties`, `n_waiting` and `broken` are read-only.

`BoundedSemaphore(value=1)` uses the semaphore methods and raises
`ValueError` when a release would exceed the initial count.

`Timer(interval, function)` runs a zero-parameter callback after the interval.
It supports `start()`, `cancel()`, `join()`, `join_timeout()`, and `is_alive()`.
Cancellation prevents execution while the timer is still waiting. Timer
arguments are supplied through closures.

`threading.local[T]()` constructs a typed slot with `get() -> Optional[T]`,
`set(value)`, and `clear()`. A dedicated thread starts with an empty slot and
releases its bindings on completion. Ordinary coroutines share the main
thread's bindings. A slot is independent of the inherited `ContextVar` chain.

`Barrier`, `Timer`, `Condition`, `Semaphore` and `BoundedSemaphore` accept
positional or named arguments in their declared order. `Thread` uses named
arguments. `threading.local[T]()` and the thread-query functions take no values.
