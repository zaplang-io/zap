---
title: concurrent.futures — executor, Future, map, wait/as_completed
status: Accepted
issue: 2072
pr:
date: 2026-12-15
domain: stdlib
supersedes:
superseded-by:
---

# `concurrent.futures`: executor, `Future`, `map`, `wait` / `as_completed`

**Status:** Accepted (covers #2072, #2073, #2074, #2075, #2076; epic #2068)

## Decision

### Surface and spelling (#2072)

- **Both spellings.** `import concurrent.futures` and `concurrent.futures.X`
  (Python) and the flat `concurrent.X` reach the same surface. The module
  linker rewrites `concurrent.futures.X` (values and types, including
  `import concurrent.futures as cf` → `cf.X`) to `concurrent.X`; any other
  dotted `concurrent.*` import stays a located ZAP3010.
- **Implementation.** Pure Zap in the `concurrent` prelude over
  `sync.Condition`, behind `Futures*` backing names (`FuturesFuture[T]`,
  `FuturesThreadPoolExecutor`) reached through seam sugar, so the Python names
  `Future` / `Executor` stay free for user types. No runtime C beyond four
  exception ids.
- **Arguments.** `submit(fn)` takes a closure `fn() -> T` (no `*args` /
  `**kwargs`: Zap has no variadic generic forwarding); `T` is inferred from a
  lambda body and is `None` for a task without a result (#2071). `fn` is
  positional-only, as in Python.
- **Pool model.** `ThreadPoolExecutor(max_workers=None, thread_name_prefix="",
  initializer=None)`. Workers are `spawn detached` coroutines on the M:N
  scheduler, started lazily (a new worker only when none is idle) up to
  `max_workers`; queued tasks run in submission order. `max_workers=None` is
  Python's `min(32, cpus + 4)`; `max_workers <= 0` raises `ValueError`.
  `thread_name_prefix` is accepted and informational. `initializer` is a
  closure (no `initargs`); if it raises, the pool is broken: pending futures
  fail with `BrokenThreadPool` and `submit` raises it.
- **`ProcessPoolExecutor`** is a located ZAP3003 pointing at the thread pool:
  coroutines already run in parallel with no interpreter lock, and Zap does
  not provide process isolation.
- **`Executor`** names the executor type (the thread pool), not an abstract
  base.

### `Future` (#2072, #2073)

- `result(timeout=None)` / `exception(timeout=None)` park the calling
  coroutine (never the scheduler worker) and can be called any number of times
  from any coroutine; a timeout raises the built-in `TimeoutError` and the task
  keeps running. A failed task's exception is stored as a first-class value
  (#2070) and `result()` re-raises the same object, so `except ValueError`
  around `result()` matches; a task failure never cancels other tasks or the
  caller's `scope:`.
- `cancel()` succeeds only for a pending task (Python); a running task is not
  interrupted — cooperative cancellation of running tasks would be a separately
  named method and is not provided.
- `add_done_callback(fn)` runs callbacks once, in registration order,
  immediately when already done; a raising callback is reported on stderr and
  does not affect the result or later callbacks.
- `set_running_or_notify_cancel` / `set_result` / `set_exception` and direct
  construction `concurrent.Future[T]()` let a future be completed by hand;
  completing a finished future raises `InvalidStateError`.
- **Failure types** are built-in exception classes: `concurrent.CancelledError`
  and `concurrent.InvalidStateError` ⊂ `Exception`, `concurrent.BrokenExecutor`
  ⊂ `RuntimeError`, `concurrent.BrokenThreadPool` ⊂ `BrokenExecutor`
  (runtime ids 53–56). `CancelledError` is what a *caller* gets for a cancelled
  future; Zap's coroutine-level `Cancelled` (⊂ `BaseException`) is a different
  event and is unchanged. Timeouts reuse the built-in `TimeoutError` (⊂
  `OSError`, as in Python).

### Shutdown and `with` (#2074)

`shutdown(wait=True, *, cancel_futures=False)` stops new submissions
(`RuntimeError` afterwards), optionally cancels queued tasks, and with
`wait=True` waits until every worker has exited; workers exit once the queue is
drained, so none stays parked. Repeated calls are harmless. `with` calls
`shutdown(wait=True)` on exit, also when the block raises (the block's
exception propagates; failed tasks do not raise at exit).

- **Program exit:** workers are detached, so an executor that is never shut
  down does not delay or hang program exit (its unfinished tasks are
  abandoned). `with` / `shutdown()` is the idiom.
- **`scope:`:** an executor is not owned by the `scope:` it is created in;
  scope cancellation or `timeout` does not cancel its workers.

### `map` (#2075)

`map(fn, iterable, /, *, timeout=None, chunksize=1)` submits every input at the
call and returns a lazy iterator of results in input order. A failing task
raises (original type) when its position is reached, after earlier results;
`timeout` runs from the call. On a failure or timeout the remaining futures are
cancelled (Python). One iterable only — use `zip` for several. `chunksize` is
accepted (must be ≥ 1) and has no effect (it only matters for a process pool).

### `wait` / `as_completed` (#2076)

- `wait(fs, timeout=None, return_when=ALL_COMPLETED)` returns a tuple of two
  **lists** `(done, not_done)` in input order, each future once. `return_when`
  is the enum `concurrent.FIRST_COMPLETED` / `FIRST_EXCEPTION` /
  `ALL_COMPLETED`, checked at compile time. A timeout returns with the
  unfinished futures in the second list (it does not raise).
- `as_completed(fs, timeout=None)` yields futures in completion order (already
  finished ones first, each once); a timeout raises `TimeoutError` with
  `"N (of M) futures unfinished"`.
- Neither cancels tasks nor raises a task's exception; both wait on one shared
  waiter that every watched future signals, so waiting parks the caller.
- `list[Future[T]]` holds one `T`: futures of different result types are not
  waited on together.

## Rationale

The prelude approach keeps the whole surface in Zap, where it type-checks and
monomorphizes per result type, and reuses the coroutine scheduler instead of OS
threads. Detached workers are what makes executor tasks independent of the
submitter's `scope:` (Python semantics) and keeps an un-shut-down executor from
hanging exit. Lists instead of sets because `Future` is not hashable by value.

## Consequences

Gaps found while building this and filed under the epic: generic generator
functions are untyped (#2460, so `map`/`as_completed` are iterator objects, the
equivalent Python protocol), `deque[fn(...)]` construction (#2461), stdlib
aliases and seam sugar (#2466), generic struct methods not checked against
type arguments (#2467), `Optional[int64]` accepting a `str` (#2468), and
keyword-only parameters of methods (#2469).
