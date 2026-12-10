# Golden fixture: net safety + error-type runtime behaviour over a loopback pair
# (zaplang-io/zap#1980, #1981, #1983). Exercises the typed-handle round-trip, a
# negative receive size (ValueError), a closed-socket port and a refused connect
# (both OSError, not a bare Exception), and a duplicate UDP bind (OSError by
# default now that udp_bind no longer forces SO_REUSEADDR). Network-free beyond
# loopback.

def srv(channel[int64] portch):
    auto l = net.listen("127.0.0.1", 0)
    portch <- net.port(l)
    auto c = net.accept(l)
    auto r = net.recv(c, 64)
    net.send(c, "echo:" + r)
    net.close_conn(c)
    net.close_listener(l)


def main():
    auto portch = channel[int64]()
    spawn srv(portch)
    auto port = <-portch

    auto c = net.connect("127.0.0.1", port)
    net.send(c, "hi")
    print(net.recv(c, 64))

    # #1981: a negative receive size is a ValueError, not a silent empty read.
    try:
        auto bad = net.recv(c, -1)
        print("neg-recv: NOFAIL")
    except ValueError:
        print("neg-recv: ValueError")
    net.close_conn(c)

    # #1980: net.port on a closed socket raises OSError (it used to return 0).
    try:
        auto p = net.port(c)
        print("closed-port: NOFAIL")
    except OSError:
        print("closed-port: OSError")

    # #1980: a refused connect is catchable as OSError. A bind+close yields a
    # definitely-free loopback port with nothing listening.
    auto l2 = net.listen("127.0.0.1", 0)
    auto freeport = net.port(l2)
    net.close_listener(l2)
    try:
        auto c2 = net.connect("127.0.0.1", freeport)
        print("refused: NOFAIL")
    except OSError:
        print("refused: OSError")

    # #1983: a duplicate UDP bind raises OSError by default (no forced reuseaddr).
    auto a = net.udp_socket()
    net.udp_bind(a, "127.0.0.1", 0)
    auto uport = net.port(a)
    auto b = net.udp_socket()
    try:
        net.udp_bind(b, "127.0.0.1", uport)
        print("dup-udp: NOFAIL")
    except OSError:
        print("dup-udp: OSError")
    net.close_conn(a)
    net.close_conn(b)
