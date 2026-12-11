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
    assert signal.stop(ch)
    assert not signal.stop(ch)
    assert not signal.stop(channel[Signal](1))

    auto old = signal.signal(Signal.SIGINT, signal.SIG_IGN)
    __raise_signal(2)
    __signal_drain()
    signal.signal(Signal.SIGINT, old)

    assert signal.SIGINT == Signal.SIGINT
    assert signal.SIGIOT == Signal.SIGABRT
    assert signal.SIGPOLL == Signal.SIGIO
    assert signal.Signals(15) == Signal.SIGTERM
    assert signal.strsignal(signal.SIGINT) == "Interrupt"
    assert signal.NSIG > signal.SIGRTMAX.value
    assert Signal.SIGINT in signal.valid_signals()
    auto sigterm = signal.SIGTERM
    scope(cancel_on=[sigterm, sigterm]):
        pass
    bool rejected = False
    try:
        signal.notify(signal.Signals(9))
    except ValueError:
        rejected = True
    assert rejected
    rejected = False
    try:
        signal.Signals(0)
    except ValueError:
        rejected = True
    assert rejected
