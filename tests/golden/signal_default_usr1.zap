# Golden fixture: signals — the default SIGUSR1 handler (ticket #77, D-0058).
#
# With no user subscription for SIGUSR1, the built-in default handler (ON by
# default) runs: it forces a GC and prints a memory-stats summary to stderr.
# `__raise_signal(10)` sends SIGUSR1; `__signal_drain()` blocks until the signal
# thread has dispatched it (so the handler has run and its stderr line is
# present), making the test deterministic. The harness checks that stderr
# contains the handler's banner (signal_default_usr1.stderr).

import signal

def main() -> int64:
    exercise_subscriptions()
    signal.signal(Signal.SIGUSR1, signal.SIG_IGN)
    signal.signal(Signal.SIGUSR1, signal.SIG_DFL)
    __raise_signal(10)
    __signal_drain()
    print("usr1 default ran")
    return 0

def exercise_subscriptions():
    scope(cancel_on=[Signal.SIGUSR1]):
        scope(cancel_on=[Signal.SIGUSR1]):
            pass
        __raise_signal(10)
        __signal_drain()
    try:
        scope(cancel_on=[Signal.SIGUSR1]):
            raise ValueError("leaving a scope")
    except ValueError:
        pass
