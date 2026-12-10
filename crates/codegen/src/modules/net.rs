//! `net` module — runtime-symbol declarations (ticket #104, D-0056).
//!
//! TCP sockets on the netpoller (#80): `listen`/`accept` server, `connect`
//! client, `recv`/`send` over opaque `ZapSock` handles, `port` for an ephemeral
//! bound port, and a `close` shared by listeners and connections. Handles flow
//! as `ptr`; byte counts and ports as `int64`; payloads as `str`/`bytes`
//! (the same `ZapStr` object). See the "net / http (#104)" section of `zaprt.c`.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    cg.declare_rt("zap_net_listen", &[p.into(), i.into()], Some(p.into()));
    // listen(host, port, backlog, reuse_port, dualstack) (#1988).
    cg.declare_rt(
        "zap_net_listen_opts",
        &[p.into(), i.into(), i.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_net_connect", &[p.into(), i.into()], Some(p.into()));
    // connect(host, port, timeout_ms, source_host, source_port) (#1988).
    cg.declare_rt(
        "zap_net_connect_opts",
        &[p.into(), i.into(), i.into(), p.into(), i.into()],
        Some(p.into()),
    );
    // connect(host, port, timeout_ms) (#1984): optional relative dial timeout.
    cg.declare_rt(
        "zap_net_connect_timeout",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_net_connect_ip_deadline",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_net_connect_deadline",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_net_set_deadline_ns", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_accept", &[p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_net_recv",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    ); // (conn, n, peek) #1991
    cg.declare_rt("zap_net_send", &[p.into(), p.into()], Some(i.into()));
    // Buffered reader (#1991): reader(conn) -> reader; readline(r) -> bytes;
    // read_exact(r, n) -> bytes.
    cg.declare_rt("zap_net_reader", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_readline", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_read_exact", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_net_port", &[p.into()], Some(i.into()));
    // getpeername / getsockname (#1986): conn -> ZapAddr handle, unpacked via the
    // two infallible getters into a (str, int64) tuple.
    cg.declare_rt("zap_net_getpeername", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_getsockname", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_addr_host", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_addr_port", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_set_timeout", &[p.into(), i.into()], None); // #1984
    cg.declare_rt("zap_net_get_timeout", &[p.into()], Some(i.into())); // #1984
    cg.declare_rt("zap_net_set_read_timeout", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_set_read_deadline", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_close", &[p.into()], None);
    cg.declare_rt("zap_net_shutdown", &[p.into(), p.into()], None); // (sock, how) #1989

    // ---- UDP datagram sockets (ticket #991, epic #985) ----
    cg.declare_rt("zap_udp_socket", &[], Some(p.into()));
    cg.declare_rt("zap_udp_socket6", &[], Some(p.into()));
    cg.declare_rt("zap_udp_bind", &[p.into(), p.into(), i.into()], None);
    cg.declare_rt("zap_udp_connect", &[p.into(), p.into(), i.into()], None);
    cg.declare_rt(
        "zap_udp_sendto",
        &[p.into(), p.into(), p.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_udp_recvfrom", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_udp_dgram_data", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_udp_dgram_host", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_udp_dgram_port", &[p.into()], Some(i.into()));

    // ---- DNS resolution surface (ticket #992, epic #985) ----
    cg.declare_rt("zap_net_lookup_host", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_lookup_ipv4", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_lookup_ipv6", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_lookup_addr", &[p.into()], Some(p.into()));

    // ---- resolver & host helpers (ticket #1995, epic #2000) ----
    cg.declare_rt("zap_net_gethostname", &[], Some(p.into()));
    cg.declare_rt("zap_net_getfqdn", &[], Some(p.into()));
    // getaddrinfo(host, port) -> ZapAddrInfo handle, unpacked via count + the three
    // positional getters into a list[(str, str, int64)].
    cg.declare_rt("zap_net_getaddrinfo", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_net_ai_count", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_ai_family", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_net_ai_host", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_net_ai_port", &[p.into(), i.into()], Some(i.into()));
    // getnameinfo(ip, port) -> ZapNameInfo handle, unpacked into (str, str).
    cg.declare_rt("zap_net_getnameinfo", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_net_ni_host", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_ni_service", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_getservbyname", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_getservbyport", &[i.into()], Some(p.into()));

    // ---- IP presentation <-> wire conversion (ticket #1261) ----
    // (family: str, text: str) -> bytes ; (family: str, packed: bytes) -> str.
    cg.declare_rt("zap_net_inet_pton", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_net_inet_ntop", &[p.into(), p.into()], Some(p.into()));

    // ---- Unix domain sockets (ticket #993, epic #985) ----
    cg.declare_rt("zap_net_listen_unix", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_connect_unix", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_unixgram_socket", &[], Some(p.into()));
    cg.declare_rt("zap_net_unixgram_bind", &[p.into(), p.into()], None);
    cg.declare_rt(
        "zap_net_sendto_unix",
        &[p.into(), p.into(), p.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_net_recvfrom_unix",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_net_unixdgram_data", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_unixdgram_path", &[p.into()], Some(p.into()));

    // ---- descriptors: socketpair / fileno / adopt-from-fd / fd passing (#1996) ----
    // socketpair() -> ZapSockPair handle, unpacked via two getters into (Socket, Socket).
    cg.declare_rt("zap_net_socketpair", &[], Some(p.into()));
    cg.declare_rt("zap_net_pair_a", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_pair_b", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_fileno", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_socket_from_fd", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_net_listener_from_fd", &[i.into()], Some(p.into()));
    // send_fds(sock, data, fds-list) -> int64 ; recv_fds(sock, bufsize, maxfds) ->
    // ZapRecvFds handle, unpacked into (data: str, fds: list[int64]).
    cg.declare_rt(
        "zap_net_send_fds",
        &[p.into(), p.into(), p.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_net_recv_fds",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_net_rfds_data", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_rfds_fds", &[p.into()], Some(p.into()));

    // ---- zero-copy / buffer I/O: recv_into / recvfrom_into / sendfile (#2395) ----
    // recv_into(conn, buf, nbytes) -> int64 count.
    cg.declare_rt(
        "zap_net_recv_into",
        &[p.into(), p.into(), i.into()],
        Some(i.into()),
    );
    // recvfrom_into(sock, buf) -> ZapRecvFromInto handle -> (count, host, port).
    cg.declare_rt(
        "zap_net_recvfrom_into",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_net_rfi_count", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_rfi_host", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_rfi_port", &[p.into()], Some(i.into()));
    // sendfile(conn, path) -> int64 bytes sent.
    cg.declare_rt("zap_net_sendfile", &[p.into(), p.into()], Some(i.into()));

    // ---- AF_UNIX peer credentials (ticket #1143, follow-up to #993) ----
    cg.declare_rt("zap_net_peer_cred", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_net_peer_cred_uid", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_peer_cred_gid", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_peer_cred_pid", &[p.into()], Some(i.into()));

    // ---- socket options (ticket #994, epic #985) ----
    cg.declare_rt("zap_net_set_reuseaddr", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_set_reuseport", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_set_nodelay", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_set_keepalive", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_set_recv_buffer", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_set_send_buffer", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_get_nodelay", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_get_keepalive", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_get_recv_buffer", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_get_send_buffer", &[p.into()], Some(i.into()));

    // ---- more socket options (ticket #1993, follow-up to #994) ----
    cg.declare_rt("zap_net_set_broadcast", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_get_broadcast", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_set_linger", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_get_linger", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_set_v6only", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_get_v6only", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_set_ttl", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_get_ttl", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_get_reuseaddr", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_net_get_reuseport", &[p.into()], Some(i.into()));

    // ---- TCP keepalive interval tuning (ticket #1141, follow-up to #994) ----
    cg.declare_rt("zap_net_set_keepalive_idle", &[p.into(), i.into()], None);
    cg.declare_rt(
        "zap_net_set_keepalive_interval",
        &[p.into(), i.into()],
        None,
    );
    cg.declare_rt("zap_net_set_keepalive_count", &[p.into(), i.into()], None);
    cg.declare_rt("zap_net_get_keepalive_idle", &[p.into()], Some(i.into()));
    cg.declare_rt(
        "zap_net_get_keepalive_interval",
        &[p.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_net_get_keepalive_count", &[p.into()], Some(i.into()));

    // ---- UDP multicast (ticket #1142, follow-up to #991/#994; #1993 extends) ----
    // join_multicast(sock, group, interface) — the interface arg is #1993.
    cg.declare_rt(
        "zap_net_join_multicast",
        &[p.into(), p.into(), p.into()],
        None,
    );
    cg.declare_rt("zap_net_leave_multicast", &[p.into(), p.into()], None);
    cg.declare_rt("zap_net_set_multicast_ttl", &[p.into(), i.into()], None);
    cg.declare_rt(
        "zap_net_set_multicast_loopback",
        &[p.into(), i.into()],
        None,
    );
    // #1993: outgoing multicast interface + the multicast option getters.
    cg.declare_rt("zap_net_set_multicast_if", &[p.into(), p.into()], None);
    cg.declare_rt("zap_net_get_multicast_ttl", &[p.into()], Some(i.into()));
    cg.declare_rt(
        "zap_net_get_multicast_loopback",
        &[p.into()],
        Some(i.into()),
    );
}
