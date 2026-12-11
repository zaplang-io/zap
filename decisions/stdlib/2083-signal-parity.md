---
title: Signal delivery and platform support
status: Accepted
issue: 2083
date: 2026-12-11
domain: stdlib
supersedes: D-0058 (signal surface)
---

# Signal delivery and platform support

## SIGINT and Ctrl-C (#2088)

An application with no handler or subscription for `SIGINT` keeps the
inherited OS disposition. A terminal Ctrl-C normally terminates the process.
The OS can terminate a blocked or CPU-bound application without waiting for
a scheduler checkpoint. Zap does not synthesize a `KeyboardInterrupt`
exception or unwind and flush buffers on that path.

A command-line application that needs cleanup can opt in to cooperative
cancellation with `scope(cancel_on=[Signal.SIGINT])`. It can also use
`signal.notify` or a handler to implement its own shutdown policy. Zap
dispatches those signal deliveries asynchronously.

## Subscriptions and dispositions (#2084–#2087)

`signal.notify(sig)` returns a capacity-one `channel[Signal]`. Use
`signal.stop(ch)` to remove the subscription. It returns true once and leaves
the channel open, including any value already buffered. Active subscribers
receive the same signal independently. Exiting a `cancel_on` scope removes its
subscription after the scope joins, including on exception or timeout. The
last subscriber restores the inherited OS disposition or Zap's diagnostic
default.

`signal.signal(sig, handler)` sets the explicit process-wide disposition and
returns the previous one. `signal.getsignal(sig)` returns that disposition, or
`SIG_DFL` when there is no explicit disposition.
Pass `signal.SIG_IGN`, `signal.SIG_DFL`, a previously saved disposition, or a
top-level `def handler(Signal sig)` with no result. `SIG_DFL` clears the explicit
disposition. When diagnostics are enabled and there are no subscriptions,
`SIGQUIT`, `SIGUSR1`, and `SIGUSR2` resume Zap's diagnostic handlers.
`SIG_IGN` suppresses default handling while independent subscriptions continue
to receive signals. Any coroutine can register. A dispatch that has already selected a handler can
finish after the disposition changes. The handler runs on a detached coroutine.
Zap has no Python frame argument and accepts top-level functions as handlers.

`@on_signal(Signal.X)` creates a subscription for the lifetime of the process.
The decorated function may take one `Signal` or no arguments and must return no
value. The compiler checks the signature at the decorator. An escaping
exception follows the detached-coroutine uncaught exception path.

## Values and portability (#2089)

`Signal` uses stable Zap discriminants. `signal.SIG*` aliases the corresponding
members and `signal.Signals(number)` constructs the enum. Alias constants
`SIGIOT`, `SIGCLD`, and `SIGPOLL` format under their primary names. `NSIG` is the
exclusive upper bound of the Zap number space. `valid_signals()` reports
platform availability, including signals reserved for the OS or runtime.
`strsignal(sig)` returns a portable English description. POSIX real-time
signals are available when the host exposes them. Zap names the intermediate
members `SIGRTMIN1` through `SIGRTMIN29`.

POSIX uses a dedicated thread and a polled self-pipe, independent of the
scheduler's I/O backend. Windows receives native console events for interrupt,
break (mapped to `SIGQUIT`), and shutdown (mapped to `SIGTERM`). The Windows
runtime also supports programmatic delivery of its advertised signals.
Subscribing to a runtime-reserved, uncatchable, or unavailable signal raises
`ValueError`. The compiler rejects known reserved members directly in
`notify`, `signal`, `@on_signal`, and `cancel_on`.

## Sending, timers and waiting (#2090)

`signal.raise_signal(sig)` sends to this process and returns without waiting
for a handler. `alarm(seconds)` returns the previous alarm's remaining seconds.
`alarm(0)` cancels it. POSIX interval timers `setitimer(which, delay, interval=0)`
and `getitimer(which)` return `(remaining, interval)` in seconds. Set with zero
delay to clear. Timer errors raise `signal.ItimerError`, an `OSError` subclass.
Windows builds expose these timer calls and report unavailability through the
same typed exception. The runtime reserves `ITIMER_PROF` and `SIGPROF`.

Use a receive or a timed `select` on a notification channel for waiting.
Native thread masks, thread-directed signals, wakeup descriptors, restart
policy, pending-signal queues, and PID file descriptors stay runtime-owned or
outside this interface. All newly added module functions are positional-only.

[Python signal reference](https://docs.python.org/3/library/signal.html)
