# Golden fixture: net socket & listen options (epic #2000 PR C). Exercises the
# #1993 option set/get round-trips (broadcast, SO_LINGER, unicast TTL, IPV6_V6ONLY,
# the reuseaddr getter, and the multicast TTL/loopback getters) and the #1988
# listen options (backlog + a second reuse_port listener on one port). All on local
# sockets with no network traffic, so the output is fully deterministic.

def main():
    # #1993 options on a UDP v4 socket (no bind / no traffic needed).
    auto u = net.udp_socket()
    net.set_broadcast(u, True)
    print(net.get_broadcast(u))  # True
    net.set_ttl(u, 7)
    print(net.get_ttl(u))  # 7
    net.set_linger(u, 3)
    print(net.get_linger(u))  # 3
    net.set_linger(u, -1)
    print(net.get_linger(u))  # -1 (lingering off)
    net.set_reuseaddr(u, True)
    print(net.get_reuseaddr(u))  # True
    net.set_multicast_ttl(u, 2)
    print(net.get_multicast_ttl(u))  # 2
    net.set_multicast_loopback(u, False)
    print(net.get_multicast_loopback(u))  # False
    net.close_conn(u)

    # IPV6_V6ONLY round-trips on an IPv6 datagram socket.
    auto u6 = net.udp_socket6()
    net.set_v6only(u6, True)
    print(net.get_v6only(u6))  # True
    net.set_v6only(u6, False)
    print(net.get_v6only(u6))  # False
    net.close_conn(u6)

    # #1988 listen options: an explicit backlog, then a SECOND reuse_port listener
    # bound to the same port (SO_REUSEPORT lets them coexist).
    auto a = net.listen("127.0.0.1", 0, backlog=64, reuse_port=True)
    auto p = net.port(a)
    auto b = net.listen("127.0.0.1", p, reuse_port=True)
    print("reuse_port=" + str(net.port(b) == p))  # reuse_port=True
    net.close_listener(a)
    net.close_listener(b)
