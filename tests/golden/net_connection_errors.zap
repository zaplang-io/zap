# Golden fixture: net connection-error hierarchy (epic #2000 PR D, #2394). A
# refused connect raises ConnectionRefusedError (⊂ ConnectionError ⊂ OSError ⊂
# Exception) carrying errno; a name-resolution failure raises gaierror (⊂ OSError).
# Deterministic: a listener is opened to reserve a loopback port, then closed, so
# connecting to that port is refused immediately; ".invalid" is an RFC-2606 name
# that never resolves. Only `main` prints, in a fixed order.

def dead_port(channel[int64] portch):
    auto l = net.listen("127.0.0.1", 0)
    auto p = net.port(l)
    net.close_listener(l)
    portch <- p


def main():
    auto portch = channel[int64]()
    spawn dead_port(portch)
    auto dead = <-portch

    # Caught as the specific subclass, carrying errno.
    try:
        auto c = net.connect("127.0.0.1", dead)
        print("unexpected-connect")
    except ConnectionRefusedError as e:
        print("refused")
        print(e.errno.is_some())

    # The same failure is caught by the parent ConnectionError ...
    try:
        auto c = net.connect("127.0.0.1", dead)
        print("unexpected-connect")
    except ConnectionError:
        print("as-connectionerror")

    # ... by OSError ...
    try:
        auto c = net.connect("127.0.0.1", dead)
        print("unexpected-connect")
    except OSError:
        print("as-oserror")

    # ... and by Exception.
    try:
        auto c = net.connect("127.0.0.1", dead)
        print("unexpected-connect")
    except Exception:
        print("as-exception")

    # A name-resolution failure is a gaierror (and is caught by OSError too).
    try:
        auto a = net.lookup_host("no-such-host.invalid")
        print("unexpected-resolve")
    except gaierror:
        print("gaierror")

    try:
        auto a = net.lookup_host("no-such-host.invalid")
        print("unexpected-resolve")
    except OSError:
        print("gaierror-as-oserror")
