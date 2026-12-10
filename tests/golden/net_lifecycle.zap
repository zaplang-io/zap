# Golden fixture: net lifecycle & stream I/O over a loopback pair (epic #2000 PR
# B). Exercises getpeername/getsockname (#1986), the `with` context manager that
# auto-closes a socket (#1989), net.shutdown half-close (#1989), and the buffered
# reader net.reader/readline/read_exact (#1991). Deterministic: the server does
# its work silently and reports one summary over a channel, so only `main` prints
# (in a fixed order), never interleaving with the server coroutine.

def srv(channel[int64] portch, channel[str] resch):
    with net.listen("127.0.0.1", 0) as l:
        portch <- net.port(l)
        with net.accept(l) as c:
            auto ph, pp = net.getpeername(c)
            auto rd = net.reader(c)
            auto line = net.readline(rd)
            auto three = net.read_exact(rd, 3)
            net.send(c, "pong")
            resch <- "peer=" + ph + " linelen=" + str(len(line)) + " exact=" + str(three, "utf-8")


def main():
    auto portch = channel[int64]()
    auto resch = channel[str]()
    spawn srv(portch, resch)
    auto port = <-portch
    str localhost = ""
    str reply = ""
    with net.connect("127.0.0.1", port) as c:
        auto lh, lp = net.getsockname(c)
        localhost = lh
        net.send(c, "hello\n")
        net.send(c, "ABC")
        net.shutdown(c, "write")
        reply = net.recv(c, 16)
    auto info = <-resch
    print(info)
    print("local=" + localhost)
    print("reply=" + reply)
