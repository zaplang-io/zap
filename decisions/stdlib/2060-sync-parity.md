---
title: Opaque synchronization primitives and Python-shaped queues
status: Accepted
issue: 2060
pr: 2411
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# Synchronization handles and Python parity (#2060)

## Opaque nominal types (#2061)

`sync.mutex()`, `sync.rlock()`, `sync.waitgroup()`, `sync.once()`, `sync.event()`,
`sync.semaphore(n)` and `sync.condition()` return distinct reference types.
Use the corresponding `sync.Mutex`, `sync.RLock`, `sync.WaitGroup`, `sync.Once`,
`sync.Event`, `sync.Semaphore` and `sync.Condition` names in declarations.
Programs that used `bytes` annotations for these values must change the
annotations. The runtime representation stays a traced pointer. Handles support
identity tests and have no byte or content operations.

The existing flat functions are positional-only. Counts must fit the signed
`int64` ABI. Timeouts take real seconds and convert integer and float arguments
to `float64` before calling the runtime.

## WaitGroup and Once failures (#2063)

WaitGroup updates are transactional. Underflow raises `ValueError` and
overflow raises `OverflowError`. Both preserve the previous count and waiters.

`sync.once_do(once, init)` runs a zero-argument callable on the current
coroutine. A successful return publishes completion. If the callable raises
or is cancelled, the exception propagates and another caller can retry.
Use `once.do(init)` or `sync.once_do(once, init)` for exception-safe
initialization. The raw `once_begin`, `once_end` and `once_abort` functions
are a low-level compatibility protocol. After `once_begin` returns true,
the winning caller must call `once_end` on success or `once_abort` on every
failure path, including cancellation. Abandoning the call without either
completion keeps the Once owned and leaves subsequent callers waiting.
Only the winner may finish or abort, and a recursive begin raises
`RuntimeError`. Both completion and abort wake waiting callers.

## Cancellable waits (#2062)

Blocking mutex acquisition is cancellable, as in Python's asyncio primitives.
All blocking sync operations and thread joins register against the innermost
lexical scope. An enclosing scope can also wake them. A handoff, timeout and
cancellation compete to complete the same waiter. When cancellation wins,
the waiter cannot consume ownership or a permit. Condition waits reacquire
their lock at the saved recursion depth before propagating cancellation.

## Happens-before edges (#2064)

Successful lock acquisitions, event waits, semaphore acquisitions, condition
notifications and thread joins carry the edges in the memory model. Failed,
timed out and cancelled attempts add no handoff edge. Semaphore permits keep
their release provenance. An initial permit does not publish the clock of an
unrelated release. Event waiters woken before a clear retain the edge from
the set that woke them.

## Object API and guards (#2065)

The capitalized sync constructors return the same primitive as their flat
counterparts. The flat calls remain available. The objects support ordinary
method keyword arguments. `sync.Semaphore(value=1)` also accepts the constructor
keyword `value`. Locks, semaphores and conditions support `with object:`.
`with wg.tracked():` brackets one task with `add(1)` and `done()`. WaitGroup
supports a deadline in seconds through `wait(timeout=...)` and `wait_timeout`.
Shareable handles are usable as module globals. A global can use a `const`
binding to prevent reassignment while its primitive remains mutable.

## Reader-writer locking (#2066)

`sync.RWMutex()` permits simultaneous readers and one exclusive writer.
Queued writers have priority over new readers and are handed the lock in
queue order. Both acquisitions are cancellable. Use `with rw.rlock():` or
`with rw.wlock():`, or pair the corresponding `acquire_read` and
`release_read` or `acquire_write` and `release_write` methods. Release of an
unheld mode raises `RuntimeError`. The lock is non-reentrant and does not
support upgrading or downgrading.

## Python-shaped queues (#2067)

The bundled `queue` module exports `Queue[T](maxsize=0)`,
`LifoQueue[T](maxsize=0)`, `PriorityQueue[T](maxsize=0)` and
`SimpleQueue[T]()`. They return `queue.BlockingQueue[T]`. Bounds at zero or
below mean unbounded. A priority queue compares elements with `<`, including
fixed tuples in lexicographic order. Use `queue.PriorityQueue[(int64, str)]()`
for pairs with an integer priority and a string payload. The deque stores
a traced heap copy of each fixed tuple so the pair outlives the caller.
Priority insertion finds a position by binary
search and then moves deque elements. Equal priorities are inserted after their
peers. FIFO and LIFO use the ends of the deque.

`put(item, block=True, timeout=None)` and `get(block=True, timeout=None)` accept
ordinary method keywords. Timed calls use one monotonic deadline in seconds
across all wakeups. The nonblocking calls raise `queue.Full` or `queue.Empty`
when the operation cannot proceed. `qsize()`, `empty()` and `full()` are
snapshots. Each successful put adds an unfinished task. `task_done()` removes
one, and `join()` waits for zero. Extra `task_done()` calls raise `ValueError`.

`shutdown()` rejects future puts and permits already-queued items to drain.
`shutdown(immediate=True)` discards queued items and clears their unfinished
task entries. Both wake all blocked callers. A closed empty queue raises
`queue.ShutDown` on get. `SimpleQueue[T]` uses the same condition-based
implementation and includes the completion and shutdown methods.

All the queues support multiple producers and consumers. The condition lock
supplies happens-before edges and its waits cooperate with scope cancellation.
Channels keep their existing rendezvous, buffering, and `select` semantics
and are the idiom for passing values between coroutines. Channel length and
capacity inspection are outside this queue API.
