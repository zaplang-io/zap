import signal

def main():
    auto ch = signal.notify(Signal.SIGTERM)
    __raise_signal(15)
    __signal_drain()
    auto sig = <-ch
    print(sig)
    print(str(sig))
    print(f"{sig}")
    print(sig.name, sig.value)
    list[Signal] received = []
    received.append(sig)
    __raise_signal(15)
    __signal_drain()
    print(<-ch)
    __raise_signal(15)
    __signal_drain()
    select:
        case selected = <-ch:
            received.append(selected)
            print(selected.name, selected.value)
    assert len(received) == 2
    assert received[0] == Signal.SIGTERM
    assert received[1] == Signal.SIGTERM
