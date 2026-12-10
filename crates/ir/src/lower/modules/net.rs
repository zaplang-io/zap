//! `net` module — lowering facet (ticket #104, D-0056).
//!
//! Each call lowers to a backing `zap_net_*` runtime entry point over
//! `str`/`int64`/handle (`ptr`) words. Socket operations may raise (connection
//! refused, reset, resolve failure) so they are emitted with `throwing_call`
//! (catchable inside `try`). `port` is also throwing since #1159 — it raises
//! ValueError on a Unix-domain socket (which has no port).

use zapc_syntax::ast;

use super::support::{call_ret, call_void, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "net", lower };

/// Emit a throwing runtime call returning a 0/1 `i64` word and compare it to 0
/// for a `bool` (`i1`) result — the throwing counterpart of `support::call_bool`,
/// used by the socket-option getters whose `getsockopt` may raise.
fn call_bool_throwing(lowerer: &mut FnLower, func: &str, args: Vec<Value>) -> (Value, Ty) {
    let word = lowerer.new_value(Ty::I64);
    lowerer.throwing_call(Some(word), func, args);
    let zero = lowerer.iconst(Ty::I64, 0);
    let d = lowerer.new_value(Ty::I1);
    lowerer.emit(Inst::ICmp {
        dest: d,
        pred: CmpPred::Ne,
        lhs: word,
        rhs: zero,
    });
    (d, Ty::I1)
}

/// Unpack a `ZapDatagram` handle (from `zap_udp_recvfrom`) into a
/// `(str, str, int64)` tuple via the three infallible field getters and the
/// tuple aggregate path (intern + StructNew + FieldSet) — the same shape
/// `process.run` uses for its `ZapProc` -> `(int64, str, str)`. The handle is
/// GC-rooted (the throwing-call dest), and no park occurs between the getters,
/// so the two `str` fields stay live while the tuple is built.
fn unpack_datagram_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let data = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(data),
        func: "zap_udp_dgram_data".to_string(),
        args: vec![h],
    });
    let host = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(host),
        func: "zap_udp_dgram_host".to_string(),
        args: vec![h],
    });
    let port = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(port),
        func: "zap_udp_dgram_port".to_string(),
        args: vec![h],
    });

    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::Ptr, Ty::Ptr, Ty::I64]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [data, host, port].into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, Ty::Struct(sid))
}

/// Unpack a `ZapUnixDatagram` handle (from `zap_net_recvfrom_unix`) into a
/// `(str, str)` tuple — the AF_UNIX datagram counterpart of
/// [`unpack_datagram_tuple`], with the sender's path in place of host/port.
fn unpack_unix_datagram_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let data = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(data),
        func: "zap_net_unixdgram_data".to_string(),
        args: vec![h],
    });
    let path = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(path),
        func: "zap_net_unixdgram_path".to_string(),
        args: vec![h],
    });

    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::Ptr, Ty::Ptr]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [data, path].into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, Ty::Struct(sid))
}

/// Unpack a `ZapPeerCred` handle (from `zap_net_peer_cred`) into a
/// `(int64, int64, int64)` tuple via the three infallible field getters.
fn unpack_peer_cred_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let getters = [
        "zap_net_peer_cred_uid",
        "zap_net_peer_cred_gid",
        "zap_net_peer_cred_pid",
    ];
    let mut fields = Vec::with_capacity(3);
    for g in getters {
        let v = lowerer.new_value(Ty::I64);
        lowerer.emit(Inst::Call {
            dest: Some(v),
            func: g.to_string(),
            args: vec![h],
        });
        fields.push(v);
    }
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::I64, Ty::I64, Ty::I64]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in fields.into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, Ty::Struct(sid))
}

/// Unpack a `ZapAddr` handle (from `zap_net_getpeername` / `getsockname`) into a
/// `(str, int64)` tuple via the two infallible field getters and the tuple
/// aggregate path — the [`unpack_datagram_tuple`] shape with two fields.
fn unpack_addr_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let host = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(host),
        func: "zap_net_addr_host".to_string(),
        args: vec![h],
    });
    let port = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(port),
        func: "zap_net_addr_port".to_string(),
        args: vec![h],
    });
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::Ptr, Ty::I64]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [host, port].into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, Ty::Struct(sid))
}

/// Unpack a `ZapNameInfo` handle (from `zap_net_getnameinfo`) into a `(str, str)`
/// tuple via the two infallible getters — the [`unpack_unix_datagram_tuple`]
/// shape (host + service, both `str`). (#1995)
fn unpack_nameinfo_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let host = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(host),
        func: "zap_net_ni_host".to_string(),
        args: vec![h],
    });
    let service = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(service),
        func: "zap_net_ni_service".to_string(),
        args: vec![h],
    });
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::Ptr, Ty::Ptr]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [host, service].into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, Ty::Struct(sid))
}

/// Unpack a `ZapSockPair` handle (from `zap_net_socketpair`) into a
/// `(net.Socket, net.Socket)` tuple via the two infallible handle getters. Both
/// fields are the opaque handle word (`Ty::Bytes`, like `accept`'s result), and
/// no park occurs between the getters, so both stay live while the tuple is built.
fn unpack_sockpair_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let a = lowerer.new_value(Ty::Bytes);
    lowerer.emit(Inst::Call {
        dest: Some(a),
        func: "zap_net_pair_a".to_string(),
        args: vec![h],
    });
    let b = lowerer.new_value(Ty::Bytes);
    lowerer.emit(Inst::Call {
        dest: Some(b),
        func: "zap_net_pair_b".to_string(),
        args: vec![h],
    });
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::Bytes, Ty::Bytes]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [a, b].into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, Ty::Struct(sid))
}

/// Unpack a `ZapRecvFds` handle (from `zap_net_recv_fds`) into a
/// `(str, list[int64])` tuple: the data string and the ordered list of received
/// descriptors, via the two infallible getters.
fn unpack_recvfds_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let data = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(data),
        func: "zap_net_rfds_data".to_string(),
        args: vec![h],
    });
    let fds = lowerer.new_value(Ty::List(Elem::I64));
    lowerer.emit(Inst::Call {
        dest: Some(fds),
        func: "zap_net_rfds_fds".to_string(),
        args: vec![h],
    });
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::Ptr, Ty::List(Elem::I64)]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [data, fds].into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, Ty::Struct(sid))
}

/// Unpack a `ZapRecvFromInto` handle (from `zap_net_recvfrom_into`) into a
/// `(int64, str, int64)` tuple: the byte count plus the numeric sender host/port,
/// via the three infallible getters (the `recvfrom` shape with the count first).
fn unpack_recvfrom_into_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let count = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(count),
        func: "zap_net_rfi_count".to_string(),
        args: vec![h],
    });
    let host = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(host),
        func: "zap_net_rfi_host".to_string(),
        args: vec![h],
    });
    let port = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(port),
        func: "zap_net_rfi_port".to_string(),
        args: vec![h],
    });
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::I64, Ty::Ptr, Ty::I64]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [count, host, port].into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, Ty::Struct(sid))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        // The socket/listener handle is an opaque GC pointer word. Sema types it
        // as `bytes` (`crates/sema/src/modules/net.rs`), so the IR carries it as
        // `Ty::Bytes`, not a bare `Ty::Ptr` (`str`): the two are the same pointer
        // word at codegen, but since #1074 (D-0241) a `bytes` and a `str` element
        // are distinct `Elem` kinds, so a handle stored in the `list[bytes]`
        // sema accepts must lower as `Ty::Bytes` or `list.append` rejects it as a
        // wrong-element-type mismatch (regression caught by
        // `net_connect_deadline_stall`).
        // listen(host, port, backlog=128, reuse_port=False, dualstack=False) (#1988):
        // the three options are optional-trailing args the seam binder leaves absent
        // on a shorter call, so synthesize their defaults and always lower to the
        // 5-arg `zap_net_listen_opts`. The bool args arrive as i64 0/1 words.
        "listen" => {
            let mut lv = a;
            while lv.len() < 5 {
                let d = match lv.len() {
                    2 => lowerer.iconst(Ty::I64, 128), // backlog
                    _ => lowerer.iconst(Ty::I64, 0),   // reuse_port / dualstack
                };
                lv.push(d);
            }
            call_ret(lowerer, "zap_net_listen_opts", lv, Ty::Bytes, true)
        }
        // connect(host, port, timeout_ms=0, source_host="", source_port=0) (#1984,
        // #1988): the three options are optional-trailing args the seam binder
        // leaves absent on a shorter positional call, so synthesize their defaults
        // and always lower to the 5-arg `zap_net_connect_opts`.
        "connect" => {
            let mut cv = a;
            while cv.len() < 5 {
                let d = match cv.len() {
                    3 => lowerer.strconst(""),       // source_host
                    _ => lowerer.iconst(Ty::I64, 0), // timeout_ms / source_port
                };
                cv.push(d);
            }
            call_ret(lowerer, "zap_net_connect_opts", cv, Ty::Bytes, true)
        }
        "connect_ip_deadline" => {
            call_ret(lowerer, "zap_net_connect_ip_deadline", a, Ty::Bytes, true)
        }
        "connect_deadline" => call_ret(lowerer, "zap_net_connect_deadline", a, Ty::Bytes, true),
        "set_deadline_ns" => call_void(lowerer, "zap_net_set_deadline_ns", a, true),
        "accept" => call_ret(lowerer, "zap_net_accept", a, Ty::Bytes, true),
        // recv(conn, n, peek=False) (#1991): `peek` is an optional trailing arg
        // the seam binder leaves absent on a positional `recv(c, n)` call, so
        // synthesize the default `peek = 0` when only two args were lowered. The
        // bool `peek` arrives as an i64 0/1 word (lower_args widens it).
        "recv" => {
            let mut rv = a;
            if rv.len() == 2 {
                let zero = lowerer.iconst(Ty::I64, 0);
                rv.push(zero);
            }
            call_ret(lowerer, "zap_net_recv", rv, Ty::Ptr, true)
        }
        "send" => call_ret(lowerer, "zap_net_send", a, Ty::I64, true),
        // Buffered reads (#1991). reader is throwing (require_plain rejects a TLS
        // handle); readline / read_exact are throwing (TimeoutError / OSError, and
        // read_exact raises EOFError / ValueError). The reader handle and the
        // bytes results are all the one GC pointer word (Ty::Bytes).
        "reader" => call_ret(lowerer, "zap_net_reader", a, Ty::Bytes, true),
        "readline" => call_ret(lowerer, "zap_net_readline", a, Ty::Bytes, true),
        "read_exact" => call_ret(lowerer, "zap_net_read_exact", a, Ty::Bytes, true),
        // Throwing since #1159: net.port on a Unix-domain socket raises ValueError
        // (it has no port), so the call must be an invoke to be catchable.
        "port" => call_ret(lowerer, "zap_net_port", a, Ty::I64, true),
        // getpeername / getsockname -> (host, port): the throwing call returns a
        // ZapAddr handle (GC pointer, rooted as the call dest), then two infallible
        // getters unpack it into the (str, int64) tuple. (#1986)
        "getpeername" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_net_getpeername", a);
            unpack_addr_tuple(lowerer, h)
        }
        "getsockname" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_net_getsockname", a);
            unpack_addr_tuple(lowerer, h)
        }
        // Throwing: a negative timeout raises ValueError (checked in the runtime).
        // Throwing: a negative timeout raises ValueError (#1984).
        "set_timeout" => call_void(lowerer, "zap_net_set_timeout", a, true),
        // Infallible getter.
        "get_timeout" => call_ret(lowerer, "zap_net_get_timeout", a, Ty::I64, false),
        "set_read_timeout" => call_void(lowerer, "zap_net_set_read_timeout", a, true),
        // Throwing: a negative deadline raises ValueError (checked in the runtime).
        "set_read_deadline" => call_void(lowerer, "zap_net_set_read_deadline", a, true),
        // Throwing since #1978: `zap_net_close` raises ValueError when handed a
        // TLS handle (closing it as a raw fd would leak the SSL session), so the
        // call must be an invoke to be catchable inside `try`.
        "close_conn" | "close_listener" => call_void(lowerer, "zap_net_close", a, true),
        // Throwing (#1989): a bad direction raises ValueError and a shutdown()
        // failure raises OSError, so the call must be an invoke to be catchable.
        "shutdown" => call_void(lowerer, "zap_net_shutdown", a, true),

        // ---- UDP datagram sockets (ticket #991, epic #985) ----
        // Constructors: socket() can fail (fd exhaustion), so throwing.
        "udp_socket" => call_ret(lowerer, "zap_udp_socket", a, Ty::Bytes, true),
        "udp_socket6" => call_ret(lowerer, "zap_udp_socket6", a, Ty::Bytes, true),
        // bind / connect may raise (bad address, family mismatch, in-use port).
        "udp_bind" => call_void(lowerer, "zap_udp_bind", a, true),
        "udp_connect" => call_void(lowerer, "zap_udp_connect", a, true),
        // sendto -> int64 bytes sent; may raise (resolve/send failure, timeout).
        "sendto" => call_ret(lowerer, "zap_udp_sendto", a, Ty::I64, true),
        // recvfrom -> (data, host, port). The throwing call returns a ZapDatagram
        // handle (GC pointer, rooted as the call dest); the three infallible
        // getters then unpack it into the (str, str, int64) tuple.
        "recvfrom" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_udp_recvfrom", a);
            unpack_datagram_tuple(lowerer, h)
        }

        // ---- DNS resolution surface (ticket #992, epic #985) ----
        // Each resolves to a `list[str]` (element kind `Ptr` = str, #1074) and may
        // raise (resolve failure / malformed IP), so emitted as a throwing call.
        "lookup_host" => call_ret(lowerer, "zap_net_lookup_host", a, Ty::List(Elem::Ptr), true),
        "lookup_ipv4" => call_ret(lowerer, "zap_net_lookup_ipv4", a, Ty::List(Elem::Ptr), true),
        "lookup_ipv6" => call_ret(lowerer, "zap_net_lookup_ipv6", a, Ty::List(Elem::Ptr), true),
        "lookup_addr" => call_ret(lowerer, "zap_net_lookup_addr", a, Ty::List(Elem::Ptr), true),

        // ---- resolver & host helpers (ticket #1995, epic #2000) ----
        // gethostname / getfqdn -> str; a syscall/resolver failure raises OSError.
        "gethostname" => call_ret(lowerer, "zap_net_gethostname", a, Ty::Ptr, true),
        "getfqdn" => call_ret(lowerer, "zap_net_getfqdn", a, Ty::Ptr, true),
        // getaddrinfo(host, port) -> list[(family, host, port)]: the throwing call
        // returns a ZapAddrInfo handle (GC pointer, rooted as the call dest), then a
        // counted loop over the infallible getters builds the tuple list (the
        // http.req_headers pattern).
        "getaddrinfo" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_net_getaddrinfo", a);
            lowerer.build_net_addrinfo_list(h)
        }
        // getnameinfo(ip, port) -> (host, service): the throwing call returns a
        // ZapNameInfo handle; the two infallible getters unpack it into (str, str).
        "getnameinfo" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_net_getnameinfo", a);
            unpack_nameinfo_tuple(lowerer, h)
        }
        // getservbyname(name) -> int64 port; getservbyport(port) -> str name. An
        // unknown service / port raises OSError.
        "getservbyname" => call_ret(lowerer, "zap_net_getservbyname", a, Ty::I64, true),
        "getservbyport" => call_ret(lowerer, "zap_net_getservbyport", a, Ty::Ptr, true),

        // ---- IP presentation <-> wire conversion (ticket #1261) ----
        // Pure parse/format over str/bytes words; malformed input, an unknown
        // family, or a bad packed width raises ValueError, so both are throwing
        // calls (invoke) to be catchable inside `try`. inet_pton returns a
        // `bytes` result (Ty::Bytes), inet_ntop a `str` (Ty::Ptr).
        "inet_pton" => call_ret(lowerer, "zap_net_inet_pton", a, Ty::Bytes, true),
        "inet_ntop" => call_ret(lowerer, "zap_net_inet_ntop", a, Ty::Ptr, true),

        // ---- Unix domain sockets (ticket #993, epic #985) ----
        "listen_unix" => call_ret(lowerer, "zap_net_listen_unix", a, Ty::Bytes, true),
        "connect_unix" => call_ret(lowerer, "zap_net_connect_unix", a, Ty::Bytes, true),
        "unixgram_socket" => call_ret(lowerer, "zap_net_unixgram_socket", a, Ty::Bytes, true),
        "unixgram_bind" => call_void(lowerer, "zap_net_unixgram_bind", a, true),
        "sendto_unix" => call_ret(lowerer, "zap_net_sendto_unix", a, Ty::I64, true),
        // recvfrom_unix -> (data, path): throwing call returns a ZapUnixDatagram
        // handle, then two infallible getters unpack it into the (str, str) tuple.
        "recvfrom_unix" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_net_recvfrom_unix", a);
            unpack_unix_datagram_tuple(lowerer, h)
        }
        // peer_cred -> (uid, gid, pid): throwing call returns a ZapPeerCred
        // handle, then three infallible getters unpack it into the int64 tuple.
        "peer_cred" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_net_peer_cred", a);
            unpack_peer_cred_tuple(lowerer, h)
        }

        // ---- socket options (ticket #994, epic #985) ----
        // Setters: bool/int value passes through as an i64 word (lower_args
        // coerces the bool). setsockopt may raise, so a throwing call.
        "set_reuseaddr" => call_void(lowerer, "zap_net_set_reuseaddr", a, true),
        "set_reuseport" => call_void(lowerer, "zap_net_set_reuseport", a, true),
        "set_nodelay" => call_void(lowerer, "zap_net_set_nodelay", a, true),
        "set_keepalive" => call_void(lowerer, "zap_net_set_keepalive", a, true),
        "set_recv_buffer" => call_void(lowerer, "zap_net_set_recv_buffer", a, true),
        "set_send_buffer" => call_void(lowerer, "zap_net_set_send_buffer", a, true),
        // Boolean getters: the runtime returns a 0/1 i64 word (throwing on a
        // getsockopt error), compared to 0 for the `bool` result.
        "get_nodelay" => call_bool_throwing(lowerer, "zap_net_get_nodelay", a),
        "get_keepalive" => call_bool_throwing(lowerer, "zap_net_get_keepalive", a),
        // Buffer-size getters -> int64.
        "get_recv_buffer" => call_ret(lowerer, "zap_net_get_recv_buffer", a, Ty::I64, true),
        "get_send_buffer" => call_ret(lowerer, "zap_net_get_send_buffer", a, Ty::I64, true),

        // ---- more socket options (ticket #1993, follow-up to #994) ----
        // Setters throw on a setsockopt failure; the bool value arrives as an i64
        // 0/1 word (lower_args widens it).
        "set_broadcast" => call_void(lowerer, "zap_net_set_broadcast", a, true),
        "set_linger" => call_void(lowerer, "zap_net_set_linger", a, true),
        "set_v6only" => call_void(lowerer, "zap_net_set_v6only", a, true),
        "set_ttl" => call_void(lowerer, "zap_net_set_ttl", a, true),
        // Boolean getters -> i64 0/1 word compared to 0 (throwing on a getsockopt
        // error); get_ttl / get_linger return the int value directly.
        "get_broadcast" => call_bool_throwing(lowerer, "zap_net_get_broadcast", a),
        "get_v6only" => call_bool_throwing(lowerer, "zap_net_get_v6only", a),
        "get_reuseaddr" => call_bool_throwing(lowerer, "zap_net_get_reuseaddr", a),
        "get_reuseport" => call_bool_throwing(lowerer, "zap_net_get_reuseport", a),
        "get_ttl" => call_ret(lowerer, "zap_net_get_ttl", a, Ty::I64, true),
        "get_linger" => call_ret(lowerer, "zap_net_get_linger", a, Ty::I64, true),

        // ---- TCP keepalive interval tuning (ticket #1141, follow-up to #994) ----
        "set_keepalive_idle" => call_void(lowerer, "zap_net_set_keepalive_idle", a, true),
        "set_keepalive_interval" => call_void(lowerer, "zap_net_set_keepalive_interval", a, true),
        "set_keepalive_count" => call_void(lowerer, "zap_net_set_keepalive_count", a, true),
        "get_keepalive_idle" => call_ret(lowerer, "zap_net_get_keepalive_idle", a, Ty::I64, true),
        "get_keepalive_interval" => {
            call_ret(lowerer, "zap_net_get_keepalive_interval", a, Ty::I64, true)
        }
        "get_keepalive_count" => call_ret(lowerer, "zap_net_get_keepalive_count", a, Ty::I64, true),

        // ---- UDP multicast (ticket #1142, follow-up to #991/#994; #1993 extends) ----
        // join_multicast(sock, group, interface="") (#1993): `interface` is an
        // optional-trailing arg the seam binder leaves absent on a 2-arg call, so
        // synthesize the empty-string default (= default interface).
        "join_multicast" => {
            let mut jv = a;
            if jv.len() == 2 {
                let empty = lowerer.strconst("");
                jv.push(empty);
            }
            call_void(lowerer, "zap_net_join_multicast", jv, true)
        }
        "leave_multicast" => call_void(lowerer, "zap_net_leave_multicast", a, true),
        "set_multicast_ttl" => call_void(lowerer, "zap_net_set_multicast_ttl", a, true),
        "set_multicast_loopback" => call_void(lowerer, "zap_net_set_multicast_loopback", a, true),
        "set_multicast_if" => call_void(lowerer, "zap_net_set_multicast_if", a, true),
        "get_multicast_ttl" => call_ret(lowerer, "zap_net_get_multicast_ttl", a, Ty::I64, true),
        "get_multicast_loopback" => {
            call_bool_throwing(lowerer, "zap_net_get_multicast_loopback", a)
        }

        // ---- descriptors: socketpair / fileno / adopt-from-fd / fd passing (#1996) ----
        // socketpair() -> (Socket, Socket): the throwing call returns a ZapSockPair
        // handle (GC pointer, rooted as the call dest); two infallible getters then
        // unpack it into the (handle, handle) tuple.
        "socketpair" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_net_socketpair", a);
            unpack_sockpair_tuple(lowerer, h)
        }
        // fileno(sock) -> int64: the raw fd (-1 when closed). Throwing (require_plain
        // rejects a TLS handle with ValueError).
        "fileno" => call_ret(lowerer, "zap_net_fileno", a, Ty::I64, true),
        // socket_from_fd / listener_from_fd(fd) -> handle: adopt an inherited fd.
        // Throwing (a bad fd raises OSError/ValueError). The handle is the Bytes word.
        "socket_from_fd" => call_ret(lowerer, "zap_net_socket_from_fd", a, Ty::Bytes, true),
        "listener_from_fd" => call_ret(lowerer, "zap_net_listener_from_fd", a, Ty::Bytes, true),
        // send_fds(sock, data, fds) -> int64 bytes sent. Throwing (OSError / ValueError).
        "send_fds" => call_ret(lowerer, "zap_net_send_fds", a, Ty::I64, true),
        // recv_fds(sock, bufsize, maxfds) -> (data, fds): the throwing call returns a
        // ZapRecvFds handle; two infallible getters unpack it into (str, list[int64]).
        "recv_fds" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_net_recv_fds", a);
            unpack_recvfds_tuple(lowerer, h)
        }

        // ---- zero-copy / buffer I/O: recv_into / recvfrom_into / sendfile (#2395) ----
        // recv_into(conn, buf, nbytes=0) -> int64: `nbytes` is an optional-trailing
        // arg the seam binder leaves absent on a 2-arg call, so synthesize 0 (= fill
        // the whole buffer). Throwing (TimeoutError / OSError / ValueError).
        "recv_into" => {
            let mut rv = a;
            if rv.len() == 2 {
                let zero = lowerer.iconst(Ty::I64, 0);
                rv.push(zero);
            }
            call_ret(lowerer, "zap_net_recv_into", rv, Ty::I64, true)
        }
        // recvfrom_into(sock, buf) -> (count, host, port): the throwing call returns a
        // ZapRecvFromInto handle; three infallible getters unpack it into the tuple.
        "recvfrom_into" => {
            let h = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(h), "zap_net_recvfrom_into", a);
            unpack_recvfrom_into_tuple(lowerer, h)
        }
        // sendfile(conn, path) -> int64 bytes streamed. Throwing (OSError / timeout).
        "sendfile" => call_ret(lowerer, "zap_net_sendfile", a, Ty::I64, true),
        _ => return Ok(None),
    }))
}
