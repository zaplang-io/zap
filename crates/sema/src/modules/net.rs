//! `net` module — sema facet (ticket #104, D-0056).
//!
//! TCP sockets on the netpoller: a client `connect`, a `listen`/`accept` server
//! loop, and `recv`/`send` over socket handles. A socket handle is a distinct
//! opaque GC type since #1977: a connection is `net.Socket` and a listener is
//! `net.Listener` ([`Ty::NetHandle`]), not the old `bytes` typing that let a
//! handle be read as data and let any `str`/`bytes`/`int` flow into a socket
//! parameter (a memory-safety hole, because the runtime casts the value to
//! `ZapSock { int kind; int fd; void *pd; ... }`). Every argument is now checked
//! against its declared kind, and cross-kind misuse (a listener where a
//! connection is expected, or vice versa) is a compile error. Both handle kinds
//! still flow through the `tls` / `http` calls that share a connection handle
//! (those widen their handle argument to accept them). TLS lives in the `tls`
//! module; UDP datagram sockets (#991), the DNS resolution surface (#992),
//! Unix domain sockets (#993), and socket options (#994, epic #985) were added
//! earlier. `import net` is accepted but not required.

use zapc_diag::ErrorCode;
use zapc_sema_types::NetHandleKind;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "net", check };

const SOCKET: Ty = Ty::NetHandle(NetHandleKind::Socket);
const LISTENER: Ty = Ty::NetHandle(NetHandleKind::Listener);
const READER: Ty = Ty::NetHandle(NetHandleKind::Reader);

/// The kind of value a `net` parameter accepts (#1977). Each method lists the
/// kind it expects per position; a supplied argument whose inferred type does
/// not match is a `ZAP4024` compile error. `Unknown` always passes — an erased
/// value (generic/`Any`/an upstream error) is never second-guessed.
#[derive(Clone, Copy)]
enum P {
    /// A connected socket handle (`net.Socket`).
    Socket,
    /// A listening socket handle (`net.Listener`).
    Listener,
    /// Either socket handle (`close_conn` / `close_listener` / `port` accept a
    /// connection or a listener — but a plaintext one only).
    AnySock,
    /// A connection handle of EITHER transport — a plaintext `net.Socket` or a
    /// TLS `tls.Conn` (a distinct opaque type since #2013; previously `bytes`).
    /// Used only by the read-timeout / read-deadline / deadline / timeout setters
    /// and the address queries, which the runtime routes through `zap_conn_*` (it
    /// dispatches on the shared `kind` tag), so they are deliberately
    /// cross-transport — unlike `recv`/`send`/`close_conn`/`port`, which are
    /// plaintext-only and reject a TLS handle (#1978). `bytes` is still accepted
    /// for an erased/untyped handle value (see
    /// decisions/stdlib/1977-net-typed-handles.md and 2013-tls-typed-handles.md).
    Conn,
    /// A text argument — host / path / name / IP / family / multicast group.
    Text,
    /// A payload: `str` or `bytes`/`bytearray` (binary data is wrapped with
    /// `bytes(...)`, the #991/`PYTHON_DIFFERENCES.md` convention).
    Data,
    /// Packed network-order octets (`bytes`), for `inet_ntop`.
    Packed,
    /// An integer — port / size / milliseconds / seconds / count / TTL /
    /// nanosecond deadline / buffer bytes.
    Int,
    /// A boolean on/off option value.
    Flag,
    /// A buffered reader handle (`net.Reader`, from `net.reader`) — consumed by
    /// `net.readline` / `net.read_exact` (#1991).
    Reader,
    /// A writable byte buffer: a `bytearray` whose storage `recv_into` /
    /// `recvfrom_into` fill in place (#2395). Only `bytearray` is accepted — an
    /// immutable `bytes` / `str` cannot be written into.
    ByteArrayMut,
    /// A `list[int]` of descriptors for `net.send_fds` (#1996).
    IntList,
}

impl P {
    /// Whether `t` is acceptable for this parameter kind. `Unknown` always
    /// passes. The handle kinds compare exactly (no cross-kind coercion); the
    /// scalar kinds accept their value type and its borrowed view where one
    /// exists.
    fn accepts(self, t: &Ty) -> bool {
        if matches!(t, Ty::Unknown) {
            return true;
        }
        match self {
            P::Socket => matches!(t, Ty::NetHandle(NetHandleKind::Socket)),
            P::Listener => matches!(t, Ty::NetHandle(NetHandleKind::Listener)),
            P::AnySock => matches!(t, Ty::NetHandle(_)),
            P::Conn => matches!(
                t,
                Ty::NetHandle(_)
                    | Ty::TlsHandle(zapc_sema_types::TlsHandleKind::Conn)
                    | Ty::Bytes
                    | Ty::BytesView
            ),
            P::Text => matches!(t, Ty::Str | Ty::StrView),
            P::Data => matches!(
                t,
                Ty::Str | Ty::StrView | Ty::Bytes | Ty::BytesView | Ty::ByteArray
            ),
            P::Packed => matches!(t, Ty::Bytes | Ty::BytesView | Ty::ByteArray),
            P::Int => t.is_int() || matches!(t, Ty::UntypedInt),
            P::Flag => matches!(t, Ty::Bool),
            P::Reader => matches!(t, Ty::NetHandle(NetHandleKind::Reader)),
            P::ByteArrayMut => matches!(t, Ty::ByteArray),
            P::IntList => {
                matches!(t, Ty::List(inner) if inner.is_int() || matches!(**inner, Ty::UntypedInt))
            }
        }
    }

    /// The expected-type phrase used in the `ZAP4024` diagnostic.
    fn label(self) -> &'static str {
        match self {
            P::Socket => "a net.Socket connection handle",
            P::Listener => "a net.Listener handle",
            P::AnySock => "a net.Socket or net.Listener handle",
            P::Conn => "a connection handle (net.Socket or a TLS connection)",
            P::Text => "a str",
            P::Data => "a str or bytes payload",
            P::Packed => "packed bytes",
            P::Int => "an int",
            P::Flag => "a bool",
            P::Reader => "a net.Reader handle",
            P::ByteArrayMut => "a bytearray",
            P::IntList => "a list[int]",
        }
    }
}

/// Check a `net` call against its positional parameter kinds (#1977): the arity
/// (ZAP4025, same wording as the shared `expect_argc`) and each argument's type
/// (ZAP4024). EVERY argument is inferred — including extras beyond the signature
/// — so argument expressions are type-checked regardless of arity, exactly as
/// the old count-only path did.
fn check_sig(checker: &mut Checker, method: &str, args: &[Arg], span: Span, params: &[P]) {
    check_sig_opt(checker, method, args, span, params, params.len());
}

/// Like [`check_sig`] but the first `required` parameters are mandatory and the
/// rest are optional trailing arguments (#1984 `connect(..., timeout_ms=)`, #1991
/// `recv(..., peek=)`). An omitted trailing optional is a positional call the
/// seam binder leaves absent, so the accepted count is `required..=params.len()`;
/// the lowering synthesizes the default for the missing tail.
fn check_sig_opt(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    span: Span,
    params: &[P],
    required: usize,
) {
    if args.len() < required || args.len() > params.len() {
        let accepted = if required == params.len() {
            format!("{}", params.len())
        } else {
            format!("{required} to {}", params.len())
        };
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "net.{method}() takes {accepted} argument(s), found {}",
                args.len()
            ),
            span,
        );
    }
    for (i, a) in args.iter().enumerate() {
        let at = checker.infer(&a.value);
        if let Some(p) = params.get(i) {
            if !p.accepts(&at) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "net.{method}() argument {} must be {}, found {}",
                        i + 1,
                        p.label(),
                        at.display()
                    ),
                    a.span,
                );
            }
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    use P::*;
    Some(match method {
        // ---- TCP stream: connect / listen / accept / recv / send ----
        // net.listen(host, port, backlog=128, reuse_port=False, dualstack=False) ->
        // listener handle (#1988). `backlog` (Int), `reuse_port` / `dualstack`
        // (Flag) are optional-trailing keywords with SeamDefaults, so the lowering
        // synthesizes the defaults when omitted.
        "listen" => {
            check_sig_opt(
                checker,
                method,
                args,
                span,
                &[Text, Int, Int, Flag, Flag],
                2,
            );
            LISTENER
        }
        // net.connect(host, port, timeout_ms=0, source_host="", source_port=0) ->
        // connection handle. `timeout_ms` (#1984) is an optional relative dial
        // timeout in ms (0 = none); `source_host` / `source_port` (#1988) bind a
        // local source address before connecting ("" = OS-chosen). All three are
        // optional-trailing keywords with SeamDefaults, so the lowering synthesizes
        // the defaults when omitted.
        "connect" => {
            check_sig_opt(checker, method, args, span, &[Text, Int, Int, Text, Int], 2);
            SOCKET
        }
        // net.connect_ip_deadline(ip, port, deadline_ns) -> connection handle.
        "connect_ip_deadline" => {
            check_sig(checker, method, args, span, &[Text, Int, Int]);
            SOCKET
        }
        // net.connect_deadline(host, port, deadline_ns) -> conn (#1138): a
        // hostname-aware bounded dial; the absolute monotonic-ns deadline covers
        // resolution + every address attempt.
        "connect_deadline" => {
            check_sig(checker, method, args, span, &[Text, Int, Int]);
            SOCKET
        }
        // net.accept(listener) -> connection handle.
        "accept" => {
            check_sig(checker, method, args, span, &[Listener]);
            SOCKET
        }
        // net.recv(conn, n, peek=False) -> str (up to n bytes; empty on EOF).
        // `peek` (#1991) leaves the bytes in the kernel buffer (MSG_PEEK). It is an
        // optional keyword with a `SeamDefault::Bool(false)`, so the binder fills
        // the hole and the facet always sees three positional args.
        "recv" => {
            check_sig_opt(checker, method, args, span, &[Socket, Int, Flag], 2);
            Ty::Str
        }
        // net.send(conn, data) -> int64 (bytes written).
        "send" => {
            check_sig(checker, method, args, span, &[Socket, Data]);
            Ty::Int64
        }
        // Buffered stream reads (#1991), the free-function surface mirroring
        // io.reader / io.readline (D-0212; the codebase does not dispatch methods
        // on opaque handles). net.reader(conn) -> a net.Reader handle.
        "reader" => {
            check_sig(checker, method, args, span, &[Socket]);
            READER
        }
        // net.readline(r) -> bytes (line incl. "\n"; empty bytes at end of stream).
        "readline" => {
            check_sig(checker, method, args, span, &[Reader]);
            Ty::Bytes
        }
        // net.read_exact(r, n) -> bytes (exactly n bytes; EOFError on a short stream).
        "read_exact" => {
            check_sig(checker, method, args, span, &[Reader, Int]);
            Ty::Bytes
        }
        // net.port(listener|conn) -> int64 (bound local port; resolves ephemeral 0).
        "port" => {
            check_sig(checker, method, args, span, &[AnySock]);
            Ty::Int64
        }
        // net.getpeername(conn) -> (host, port): the remote address; net.getsockname
        // (sock) -> (host, port): the local address (#1986). A read-only address
        // query, so valid on a plaintext OR a TLS connection (Conn). AF_UNIX raises
        // ValueError at runtime; an unconnected/closed socket raises OSError.
        "getpeername" | "getsockname" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Tuple(vec![Ty::Str, Ty::Int64])
        }
        // Deadline / timeout setters act on a connection of EITHER transport: the
        // runtime routes them through `zap_conn_*`, which dispatches on the shared
        // `kind` tag, so a TLS handle is valid here (unlike recv/send/close/port).
        "set_deadline_ns" | "set_read_timeout" | "set_read_deadline" => {
            check_sig(checker, method, args, span, &[Conn, Int]);
            Ty::Unit
        }
        // net.set_timeout(sock, ms) (#1984): the unified operation timeout (bounds
        // accept, send, recv — Python's settimeout). 0 = none. Cross-transport.
        "set_timeout" => {
            check_sig(checker, method, args, span, &[Conn, Int]);
            Ty::Unit
        }
        // net.get_timeout(sock) -> int64 ms (0 = none). Infallible.
        "get_timeout" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Int64
        }
        // `close` is a reserved keyword (channel close); a socket close is spelled
        // `net.close_conn` / `net.close_listener` (both close any socket handle).
        "close_conn" | "close_listener" => {
            check_sig(checker, method, args, span, &[AnySock]);
            Ty::Unit
        }
        // net.shutdown(sock, how) (#1989): half-close "read" | "write" | "both".
        // Plaintext only (a TLS handle is `bytes`, which AnySock rejects — shutting
        // down a TLS socket's raw fd would desync the session).
        "shutdown" => {
            check_sig(checker, method, args, span, &[AnySock, Text]);
            Ty::Unit
        }

        // ---- UDP datagram sockets (ticket #991, epic #985) ----
        "udp_socket" | "udp_socket6" => {
            check_sig(checker, method, args, span, &[]);
            SOCKET
        }
        "udp_bind" => {
            check_sig(checker, method, args, span, &[Socket, Text, Int]);
            Ty::Unit
        }
        "udp_connect" => {
            check_sig(checker, method, args, span, &[Socket, Text, Int]);
            Ty::Unit
        }
        "sendto" => {
            check_sig(checker, method, args, span, &[Socket, Data, Text, Int]);
            Ty::Int64
        }
        // net.recvfrom(sock, n) -> (data, host, port).
        "recvfrom" => {
            check_sig(checker, method, args, span, &[Socket, Int]);
            Ty::Tuple(vec![Ty::Str, Ty::Str, Ty::Int64])
        }

        // ---- DNS resolution surface (ticket #992, epic #985) ----
        "lookup_host" | "lookup_ipv4" | "lookup_ipv6" | "lookup_addr" => {
            check_sig(checker, method, args, span, &[Text]);
            Ty::List(Box::new(Ty::Str))
        }

        // ---- resolver & host helpers (ticket #1995, epic #2000) ----
        // net.gethostname() -> str; net.getfqdn() -> str (no arguments).
        "gethostname" | "getfqdn" => {
            check_sig(checker, method, args, span, &[]);
            Ty::Str
        }
        // net.getaddrinfo(host, port) -> list[(family, host, port)]: an ORDERED
        // list of tuples (dict/set order is unspecified in Zap), family as
        // "ipv4"/"ipv6" (the #992 no-AF_*-constants style).
        "getaddrinfo" => {
            check_sig(checker, method, args, span, &[Text, Int]);
            Ty::List(Box::new(Ty::Tuple(vec![Ty::Str, Ty::Str, Ty::Int64])))
        }
        // net.getnameinfo(ip, port) -> (host, service).
        "getnameinfo" => {
            check_sig(checker, method, args, span, &[Text, Int]);
            Ty::Tuple(vec![Ty::Str, Ty::Str])
        }
        // net.getservbyname(name) -> int64 port.
        "getservbyname" => {
            check_sig(checker, method, args, span, &[Text]);
            Ty::Int64
        }
        // net.getservbyport(port) -> str name.
        "getservbyport" => {
            check_sig(checker, method, args, span, &[Int]);
            Ty::Str
        }

        // ---- IP presentation <-> wire conversion (ticket #1261) ----
        // net.inet_pton(family, text) -> bytes.
        "inet_pton" => {
            check_sig(checker, method, args, span, &[Text, Text]);
            Ty::Bytes
        }
        // net.inet_ntop(family, packed) -> str.
        "inet_ntop" => {
            check_sig(checker, method, args, span, &[Text, Packed]);
            Ty::Str
        }

        // ---- Unix domain sockets (ticket #993, epic #985) ----
        "listen_unix" => {
            check_sig(checker, method, args, span, &[Text]);
            LISTENER
        }
        "connect_unix" => {
            check_sig(checker, method, args, span, &[Text]);
            SOCKET
        }
        "unixgram_socket" => {
            check_sig(checker, method, args, span, &[]);
            SOCKET
        }
        "unixgram_bind" => {
            check_sig(checker, method, args, span, &[Socket, Text]);
            Ty::Unit
        }
        "sendto_unix" => {
            check_sig(checker, method, args, span, &[Socket, Data, Text]);
            Ty::Int64
        }
        // net.recvfrom_unix(sock, n) -> (data, path).
        "recvfrom_unix" => {
            check_sig(checker, method, args, span, &[Socket, Int]);
            Ty::Tuple(vec![Ty::Str, Ty::Str])
        }
        // net.peer_cred(sock) -> (uid, gid, pid).
        "peer_cred" => {
            check_sig(checker, method, args, span, &[Socket]);
            Ty::Tuple(vec![Ty::Int64, Ty::Int64, Ty::Int64])
        }

        // ---- socket options (ticket #994, epic #985) ----
        "set_reuseaddr" | "set_reuseport" | "set_nodelay" | "set_keepalive" => {
            check_sig(checker, method, args, span, &[Socket, Flag]);
            Ty::Unit
        }
        "set_recv_buffer" | "set_send_buffer" => {
            check_sig(checker, method, args, span, &[Socket, Int]);
            Ty::Unit
        }
        "get_nodelay" | "get_keepalive" => {
            check_sig(checker, method, args, span, &[Socket]);
            Ty::Bool
        }
        "get_recv_buffer" | "get_send_buffer" => {
            check_sig(checker, method, args, span, &[Socket]);
            Ty::Int64
        }

        // ---- more socket options (ticket #1993, follow-up to #994) ----
        // Boolean on/off options.
        "set_broadcast" | "set_v6only" => {
            check_sig(checker, method, args, span, &[Socket, Flag]);
            Ty::Unit
        }
        // Integer options: linger seconds (-1 = off) and the unicast TTL / hop limit.
        "set_linger" | "set_ttl" => {
            check_sig(checker, method, args, span, &[Socket, Int]);
            Ty::Unit
        }
        // Boolean getters.
        "get_broadcast" | "get_v6only" | "get_reuseaddr" | "get_reuseport" => {
            check_sig(checker, method, args, span, &[Socket]);
            Ty::Bool
        }
        // Integer getters.
        "get_linger" | "get_ttl" => {
            check_sig(checker, method, args, span, &[Socket]);
            Ty::Int64
        }

        // ---- TCP keepalive interval tuning (ticket #1141, follow-up to #994) ----
        "set_keepalive_idle" | "set_keepalive_interval" | "set_keepalive_count" => {
            check_sig(checker, method, args, span, &[Socket, Int]);
            Ty::Unit
        }
        "get_keepalive_idle" | "get_keepalive_interval" | "get_keepalive_count" => {
            check_sig(checker, method, args, span, &[Socket]);
            Ty::Int64
        }

        // ---- UDP multicast (ticket #1142, follow-up to #991/#994; #1993 extends) ----
        // net.join_multicast(sock, group, iface="") (#1993): `iface` is an
        // optional-trailing keyword (SeamDefault::Str(""), = default interface).
        // Named `iface` (not `interface`, a reserved keyword).
        "join_multicast" => {
            check_sig_opt(checker, method, args, span, &[Socket, Text, Text], 2);
            Ty::Unit
        }
        "leave_multicast" => {
            check_sig(checker, method, args, span, &[Socket, Text]);
            Ty::Unit
        }
        "set_multicast_ttl" => {
            check_sig(checker, method, args, span, &[Socket, Int]);
            Ty::Unit
        }
        "set_multicast_loopback" => {
            check_sig(checker, method, args, span, &[Socket, Flag]);
            Ty::Unit
        }
        // net.set_multicast_if(sock, interface) (#1993): outgoing interface.
        "set_multicast_if" => {
            check_sig(checker, method, args, span, &[Socket, Text]);
            Ty::Unit
        }
        // net.get_multicast_ttl(sock) -> int64; net.get_multicast_loopback(sock) -> bool.
        "get_multicast_ttl" => {
            check_sig(checker, method, args, span, &[Socket]);
            Ty::Int64
        }
        "get_multicast_loopback" => {
            check_sig(checker, method, args, span, &[Socket]);
            Ty::Bool
        }

        // ---- descriptors: socketpair / fileno / adopt-from-fd / fd passing (#1996) ----
        // net.socketpair() -> (net.Socket, net.Socket): a connected AF_UNIX pair.
        "socketpair" => {
            check_sig(checker, method, args, span, &[]);
            Ty::Tuple(vec![SOCKET, SOCKET])
        }
        // net.fileno(sock) -> int64: the raw fd (-1 when closed). Plaintext only, so
        // AnySock (a listener or a connection, never a TLS handle).
        "fileno" => {
            check_sig(checker, method, args, span, &[AnySock]);
            Ty::Int64
        }
        // net.socket_from_fd(fd) -> net.Socket ; net.listener_from_fd(fd) ->
        // net.Listener: adopt an inherited descriptor (takes ownership).
        "socket_from_fd" => {
            check_sig(checker, method, args, span, &[Int]);
            SOCKET
        }
        "listener_from_fd" => {
            check_sig(checker, method, args, span, &[Int]);
            LISTENER
        }
        // net.send_fds(sock, data, fds) -> int64 bytes sent: send `data` plus a list
        // of descriptors over an AF_UNIX socket (SCM_RIGHTS).
        "send_fds" => {
            check_sig(checker, method, args, span, &[Socket, Data, IntList]);
            Ty::Int64
        }
        // net.recv_fds(sock, bufsize, maxfds) -> (data, fds): receive up to `bufsize`
        // data bytes and up to `maxfds` descriptors as an ORDERED list[int64].
        "recv_fds" => {
            check_sig(checker, method, args, span, &[Socket, Int, Int]);
            Ty::Tuple(vec![Ty::Str, Ty::List(Box::new(Ty::Int64))])
        }

        // ---- zero-copy / buffer I/O: recv_into / recvfrom_into / sendfile (#2395) ----
        // net.recv_into(conn, buf, nbytes=0) -> int64: read into the caller's
        // bytearray (no allocation), returning the count. `nbytes` is an optional
        // trailing keyword (SeamDefault::Int("0") = fill the whole buffer).
        "recv_into" => {
            check_sig_opt(checker, method, args, span, &[Socket, ByteArrayMut, Int], 2);
            Ty::Int64
        }
        // net.recvfrom_into(sock, buf) -> (count, host, port): the datagram form.
        "recvfrom_into" => {
            check_sig(checker, method, args, span, &[Socket, ByteArrayMut]);
            Ty::Tuple(vec![Ty::Int64, Ty::Str, Ty::Int64])
        }
        // net.sendfile(conn, path) -> int64 bytes streamed: stream a file to the
        // socket (path-based — see the ADR divergence from CPython's file object).
        "sendfile" => {
            check_sig(checker, method, args, span, &[Socket, Text]);
            Ty::Int64
        }
        _ => return None,
    })
}
