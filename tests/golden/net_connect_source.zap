# Golden fixture: net.connect source address (epic #2000 PR C, #1988). The client
# binds a local source address before connecting; the server's getpeername must
# then report EXACTLY the client's own getsockname (the bound source), proving the
# source-address bind took effect. Deterministic: the ephemeral source port is
# whatever the OS picks, but both sides observe the SAME address, so the equality
# is always True regardless of the actual port. The server works silently and
# reports once over channels, so only main prints.

def srv(channel[int64] portch, channel[str] hostch, channel[int64] peerportch):
    with net.listen("127.0.0.1", 0) as l:
        portch <- net.port(l)
        with net.accept(l) as c:
            auto ph, pp = net.getpeername(c)
            hostch <- ph
            peerportch <- pp


def main():
    auto portch = channel[int64]()
    auto hostch = channel[str]()
    auto peerportch = channel[int64]()
    spawn srv(portch, hostch, peerportch)
    auto port = <-portch
    str peerhost = ""
    int64 peerport = 0
    str localhost = ""
    int64 localport = 0
    with net.connect("127.0.0.1", port, source_host="127.0.0.1", source_port=0) as c:
        auto lh, lp = net.getsockname(c)
        localhost = lh
        localport = lp
        peerhost = <-hostch
        peerport = <-peerportch
    print("source_host=" + peerhost)
    print("match=" + str(localhost == peerhost and localport == peerport))
