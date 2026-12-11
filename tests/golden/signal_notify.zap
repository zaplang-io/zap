import signal

def echo_term(Signal sig):
    assert sig == Signal.SIGTERM
    signal.raise_signal(Signal.SIGINT)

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

    auto ack = signal.notify(Signal.SIGINT)
    auto previous = signal.signal(Signal.SIGTERM, echo_term)
    auto registered = signal.getsignal(Signal.SIGTERM)
    signal.signal(Signal.SIGTERM, previous)
    signal.signal(Signal.SIGTERM, registered)
    signal.raise_signal(Signal.SIGTERM)
    assert <-ack == Signal.SIGINT
    signal.signal(Signal.SIGTERM, previous)
    assert signal.stop(ack)
    timers()

def timers():
    when target.os == .windows:
        bool unavailable = False
        try:
            signal.getitimer(signal.ITIMER_REAL)
        except signal.ItimerError:
            unavailable = True
        assert unavailable
    else:
        auto alarms = signal.notify(Signal.SIGALRM)
        assert signal.alarm(10) == 0
        auto remaining = signal.alarm(0)
        assert remaining > 0 and remaining <= 10
        assert signal.alarm(0) == 0
        try:
            auto previous = signal.setitimer(signal.ITIMER_REAL, 0.05, 0.05)
            assert previous[0] == 0.0 and previous[1] == 0.0
            auto current = signal.getitimer(signal.ITIMER_REAL)
            assert current[0] >= 0.0 and current[0] <= 0.05
            assert current[1] == 0.05
            assert <-alarms == Signal.SIGALRM
            assert <-alarms == Signal.SIGALRM
        finally:
            signal.setitimer(signal.ITIMER_REAL, 0)
            assert signal.stop(alarms)
        bool rejected = False
        try:
            signal.setitimer(signal.ITIMER_REAL, -1.0)
        except signal.ItimerError:
            rejected = True
        assert rejected
        rejected = False
        try:
            signal.getitimer(signal.ITIMER_PROF)
        except OSError:
            rejected = True
        assert rejected
