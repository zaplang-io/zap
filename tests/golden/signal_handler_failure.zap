import signal
import time

def on_term(Signal sig):
    assert sig == Signal.SIGTERM
    try:
        raise ValueError("caught inside signal handler")
    except ValueError:
        print("caught")
    finally:
        print("cleanup")
    raise RuntimeError("uncaught signal handler failure")

def main():
    signal.signal(Signal.SIGTERM, on_term)
    signal.raise_signal(Signal.SIGTERM)
    __signal_drain()
    time.sleep_for(time.seconds(10))
    print("unreachable")
