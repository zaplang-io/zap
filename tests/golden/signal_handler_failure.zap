import time

@on_signal(Signal.SIGTERM)
def on_term():
    try:
        raise ValueError("caught inside signal handler")
    except ValueError:
        print("caught")
    finally:
        print("cleanup")
    raise RuntimeError("uncaught signal handler failure")

def main():
    __raise_signal(15)
    __signal_drain()
    time.sleep_for(time.seconds(10))
    print("unreachable")
