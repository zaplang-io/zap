# Golden fixture: net input validation (zaplang-io/zap#1981). An out-of-range
# port, an embedded NUL in a host name, and a negative/oversized socket buffer
# all raise a catchable ValueError BEFORE any I/O — closing the glibc
# port-wrap-mod-65536, host-truncated-at-NUL and int64->int-truncation holes.
# Network-free: nothing connects or binds a real peer (the ephemeral listen at
# the end binds loopback and closes immediately).

def main():
    # Port must be 0..65535. 65536 wraps to 0 and -1 is nonsense without the check.
    try:
        auto l = net.listen("127.0.0.1", 65536)
        print("port-65536: NOFAIL")
    except ValueError:
        print("port-65536: ValueError")
    try:
        auto c = net.connect("127.0.0.1", -1)
        print("port-neg: NOFAIL")
    except ValueError:
        print("port-neg: ValueError")

    # An embedded NUL truncates the host as a C string and defeats a suffix check.
    try:
        auto c2 = net.connect("127.0.0.1\x00.evil.example", 80)
        print("nul-host: NOFAIL")
    except ValueError:
        print("nul-host: ValueError")

    # A socket buffer size is a C int; negative / > INT_MAX is rejected.
    auto s = net.udp_socket()
    try:
        net.set_recv_buffer(s, -1)
        print("buf-neg: NOFAIL")
    except ValueError:
        print("buf-neg: ValueError")
    try:
        net.set_send_buffer(s, 4294967296)
        print("buf-huge: NOFAIL")
    except ValueError:
        print("buf-huge: ValueError")
    net.close_conn(s)

    # A valid boundary: an ephemeral (port 0) bind still works.
    auto lok = net.listen("127.0.0.1", 0)
    print("port-0: ok")
    net.close_listener(lok)
