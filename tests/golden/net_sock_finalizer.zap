# Golden fixture: net socket GC finalizer (epic #2000 PR D, #2397). A socket
# handle dropped WITHOUT close_conn has its fd reclaimed by the GC finalizer. The
# critical property (the regression that pulled the #1989 finalizer): reclaiming
# dropped sockets under GC pressure must NOT disturb a live connection whose
# handle is still in use. Deterministic over a loopback pair; only `main` prints.

def srv(channel[int64] portch, channel[str] resch):
    with net.listen("127.0.0.1", 0, backlog=64) as l:
        portch <- net.port(l)
        with net.accept(l) as c:
            auto m = net.recv(c, 16)
            net.send(c, "live:" + m)
            resch <- "done"


def make_and_drop(int64 port):
    # Connect and let the handle go out of scope unclosed: its fd is left to the
    # GC finalizer (#2397), never an explicit close_conn.
    auto tmp = net.connect("127.0.0.1", port)


def main():
    auto portch = channel[int64]()
    auto resch = channel[str]()
    spawn srv(portch, resch)
    auto port = <-portch
    with net.connect("127.0.0.1", port) as live:
        # Churn: open and drop many unclosed sockets, forcing finalizers to run.
        int64 i = 0
        while i < 8:
            make_and_drop(port)
            gc.collect()
            i = i + 1
        gc.collect()
        gc.collect()
        # The live connection is unharmed by the finalizers that closed the
        # dropped sockets' fds.
        net.send(live, "ping")
        print(net.recv(live, 16))
    auto info = <-resch
    print(info)
