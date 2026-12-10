# Golden fixture: net zero-copy / buffer I/O (epic #2000 PR D, #2395). recv_into
# fills a caller bytearray from a loopback TCP stream; sendfile streams a temp
# file to the socket; recvfrom_into fills a bytearray from a UDP datagram.
# Deterministic: each server does its work silently and reports a summary over a
# channel, so only `main` prints, in a fixed order.

def srv(channel[int64] portch, channel[str] resch):
    with net.listen("127.0.0.1", 0) as l:
        portch <- net.port(l)
        with net.accept(l) as c:
            # recv_into side: send a known 5-byte payload.
            net.send(c, "HELLO")
            # sendfile side: read the 11 streamed bytes back and report the length.
            auto rd = net.reader(c)
            auto got = net.read_exact(rd, 11)
            resch <- "srv_got=" + str(len(got))


def udpsrv(channel[int64] portch, channel[str] resch):
    auto u = net.udp_socket()
    net.udp_bind(u, "127.0.0.1", 0)
    portch <- net.port(u)
    auto buf = bytearray(32)
    auto cnt, host, port = net.recvfrom_into(u, buf)
    resch <- "udp_cnt=" + str(cnt) + " from=" + str(len(host) > 0)
    net.close_conn(u)


def main():
    # ---- recv_into + sendfile over loopback TCP ----
    auto portch = channel[int64]()
    auto resch = channel[str]()
    spawn srv(portch, resch)
    auto port = <-portch
    with net.connect("127.0.0.1", port) as c:
        auto buf = bytearray(16)
        auto n = net.recv_into(c, buf)
        print("recv_into=" + str(n))
        auto fdx, path = fs.mkstemp()
        fs.write_file(path, "0123456789A")
        auto sent = net.sendfile(c, path)
        print("sendfile=" + str(sent))
    auto info = <-resch
    print(info)

    # ---- recvfrom_into over loopback UDP ----
    auto uportch = channel[int64]()
    auto uresch = channel[str]()
    spawn udpsrv(uportch, uresch)
    auto uport = <-uportch
    auto cu = net.udp_socket()
    net.sendto(cu, "datagram", "127.0.0.1", uport)
    auto uinfo = <-uresch
    print(uinfo)
    net.close_conn(cu)
