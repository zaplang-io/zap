# Golden fixture: the net/tls transport guard, reverse direction
# (zaplang-io/zap#1978). tls.send / tls.recv / tls.close_conn on a PLAINTEXT net
# handle raise a catchable ValueError instead of casting it to ZapTls and reading
# an SSL* from beyond the ZapSock fields (out of bounds). The FORWARD direction
# (net.* on a tls handle) is a COMPILE error now that net handles are typed
# (#1977), so it cannot be reached at runtime — see the net_typed_handles_1977
# sema tests. A plain, unconnected UDP socket is a convenient plaintext handle;
# the guard fires before any I/O, so no server or handshake is needed.

import tls


def main():
    auto s = net.udp_socket()
    try:
        auto n = tls.send(s, "x")
        print("tls.send-on-plain: NOFAIL")
    except ValueError:
        print("tls.send-on-plain: ValueError")
    try:
        auto r = tls.recv(s, 8)
        print("tls.recv-on-plain: NOFAIL")
    except ValueError:
        print("tls.recv-on-plain: ValueError")
    try:
        tls.close_conn(s)
        print("tls.close-on-plain: NOFAIL")
    except ValueError:
        print("tls.close-on-plain: ValueError")
    net.close_conn(s)
