//! `tls` module — lowering facet (tickets #147, #488; D-0062, D-0093).
//!
//! Each call lowers to a backing `zap_tls_*` runtime entry point over
//! `str`/`int64`/handle (`ptr`) words. The handshake, I/O, `listen`/`accept` and
//! the test server can raise (connect/bind failure, certificate verification
//! failure, protocol error, accept on a closed listener) so they are emitted
//! with `throwing_call` (catchable inside `try`). `close_conn` also throws since
//! #1978 (it rejects a plaintext net handle); `port` and `close_listener` are
//! infallible plain calls. See the "tls" sections of `zaprt.c`.

use zapc_syntax::ast;

use super::support::{call_ret, call_void, empty_str, lower_args};
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "tls", lower };

/// The `tls` module's constant lowering (#2020/#2022/#2024, epic #2031): a
/// `tls.<CONST>` policy constant lowers to its stable semantic `int64` value (the
/// shared table in `zapc_syntax`, the sema twin reads the same). The runtime maps
/// the value to the OpenSSL constant.
pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "tls",
    lower: |lowerer, name| {
        zapc_syntax::seam_sigs::tls_const_value(name).map(|v| (lowerer.iconst(Ty::I64, v), Ty::I64))
    },
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // tls.connect(host, port, ctx=, timeout=) (#2010). Seam-bound args:
    // [host, port, (ctx | None)?, (timeout)?]. `ctx` is an optional interior
    // positional padded to `Expr::None` when only `timeout=` is given — and
    // `Expr::None` is NOT a lowerable expression (it would hit ZAP6001), so
    // `connect` is handled BEFORE the shared `lower_args` below and lowers only
    // the real arguments: host, port, the context if present, and the timeout
    // (0 = none). The context's presence is read from the AST (a lowered value
    // can't be told from a real handle). A TLS handle is an opaque GC pointer
    // word typed `bytes` (like `net`), so the IR uses `Ty::Bytes`.
    if method == "connect" {
        let hp = lower_args(lowerer, &args[0..2])?;
        let host = hp[0];
        let port = hp[1];
        let has_ctx = args.len() >= 3 && !matches!(&args[2].value, ast::Expr::None(_));
        let ctx = if has_ctx {
            Some(lower_args(lowerer, &args[2..3])?[0])
        } else {
            None
        };
        let timeout = if args.len() >= 4 {
            lower_args(lowerer, &args[3..4])?[0]
        } else {
            lowerer.iconst(Ty::I64, 0)
        };
        return Ok(Some(match ctx {
            Some(ctx) => call_ret(
                lowerer,
                "zap_tls_connect_ctx",
                vec![ctx, host, port, timeout],
                Ty::Bytes,
                true,
            ),
            None => call_ret(
                lowerer,
                "zap_tls_connect",
                vec![host, port, timeout],
                Ty::Bytes,
                true,
            ),
        }));
    }
    // tls.listen has two positional forms (#2024): the self-contained 4-arg
    // `listen(host, port, cert, key)` and the 3-arg `listen(host, port, ctx)` over
    // a prebuilt server context. They map to different runtime symbols, so the
    // form is read from the argument count (both are positional; a context handle
    // and a key path lower to the same word, so the AST shape decides). The server
    // context's SSL_CTX is ref-counted into the listener by the runtime.
    if method == "listen" {
        let a = lower_args(lowerer, args)?;
        return Ok(Some(if a.len() == 3 {
            call_ret(lowerer, "zap_tls_listen_ctx", a, Ty::Bytes, true)
        } else {
            call_ret(lowerer, "zap_tls_listen", a, Ty::Bytes, true)
        }));
    }
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        "connect_resolved" => call_ret(lowerer, "zap_tls_connect_resolved", a, Ty::Bytes, true),
        "connect_insecure" => call_ret(lowerer, "zap_tls_connect_insecure", a, Ty::Bytes, true),
        // TLS contexts (#560; config surface #2020/#2022/#2024): constructors
        // return an opaque handle; the loaders/setters mutate the context and
        // return unit. Omitted trailing optionals (purpose / the CA sources /
        // keyfile / password) are padded here — `0` for the leading int `purpose`,
        // `""` for a string — so the fixed-arity runtime symbol always gets its
        // full word list on an all-positional call (the seam fills interior holes
        // of a keyword call via the SeamDefault rows).
        "create_default_context" => {
            // [purpose, cafile, capath, cadata]: pad a missing leading purpose
            // with 0, then the string sources with "".
            let mut args = a;
            if args.is_empty() {
                let z = lowerer.iconst(Ty::I64, 0);
                args.push(z);
            }
            while args.len() < 4 {
                let e = empty_str(lowerer);
                args.push(e);
            }
            call_ret(
                lowerer,
                "zap_tls_create_default_context",
                args,
                Ty::Ptr,
                true,
            )
        }
        "SSLContext" => {
            // [purpose]: pad a missing purpose with 0.
            let mut args = a;
            if args.is_empty() {
                let z = lowerer.iconst(Ty::I64, 0);
                args.push(z);
            }
            call_ret(lowerer, "zap_tls_ssl_context", args, Ty::Ptr, true)
        }
        "load_verify_locations" => {
            // [ctx, cafile, capath, cadata]: pad the string sources to 3.
            let mut args = a;
            while args.len() < 4 {
                let e = empty_str(lowerer);
                args.push(e);
            }
            call_void(lowerer, "zap_tls_load_verify_locations", args, true)
        }
        "load_cert_chain" => {
            // [ctx, certfile, keyfile, password]: pad keyfile/password to 4.
            let mut args = a;
            while args.len() < 4 {
                let e = empty_str(lowerer);
                args.push(e);
            }
            call_void(lowerer, "zap_tls_load_cert_chain", args, true)
        }
        // #2020 context-configuration setters (all may raise: a bad cipher /
        // version / invalid combination), so a throwing call.
        "set_minimum_version" => call_void(lowerer, "zap_tls_set_min_version", a, true),
        "set_maximum_version" => call_void(lowerer, "zap_tls_set_max_version", a, true),
        "set_ciphers" => call_void(lowerer, "zap_tls_set_ciphers", a, true),
        "set_ciphersuites" => call_void(lowerer, "zap_tls_set_ciphersuites", a, true),
        // get_ciphers / get_ca_certs -> a `list[str]` (element kind Ptr = str,
        // #1074); cert_store_stats -> a `dict[str, int]`. The IR type is the opaque
        // GC pointer word, like the net list-returning helpers.
        "get_ciphers" => call_ret(lowerer, "zap_tls_get_ciphers", a, Ty::Ptr, true),
        // set_alpn_protocols(ctx, list) -> the ALPN list is one GC pointer word
        // (the ZapList), walked by the runtime; role-aware (offer vs select).
        "set_alpn_protocols" => call_void(lowerer, "zap_tls_set_alpn_protocols", a, true),
        // set_check_hostname(ctx, bool): lower_args coerced the bool to i64.
        "set_check_hostname" => call_void(lowerer, "zap_tls_set_check_hostname", a, true),
        "set_verify_mode" => call_void(lowerer, "zap_tls_set_verify_mode", a, true),
        "get_verify_mode" => call_ret(lowerer, "zap_tls_get_verify_mode", a, Ty::I64, true),
        "set_verify_flags" => call_void(lowerer, "zap_tls_set_verify_flags", a, true),
        "set_options" => call_void(lowerer, "zap_tls_set_options", a, true),
        // selected_alpn_protocol(conn) -> str (empty if none negotiated).
        "selected_alpn_protocol" => {
            call_ret(lowerer, "zap_tls_selected_alpn_protocol", a, Ty::Ptr, true)
        }
        // #2022 default trust + introspection.
        "set_default_verify_paths" | "load_default_certs" => {
            call_void(lowerer, "zap_tls_set_default_verify_paths", a, true)
        }
        "get_ca_certs" => call_ret(lowerer, "zap_tls_get_ca_certs", a, Ty::Ptr, true),
        "cert_store_stats" => call_ret(lowerer, "zap_tls_cert_store_stats", a, Ty::Ptr, true),
        // #2024 per-name SNI certificate table.
        "set_sni_cert" => {
            // [ctx, servername, certfile, keyfile]: pad keyfile to 4.
            let mut args = a;
            while args.len() < 4 {
                let e = empty_str(lowerer);
                args.push(e);
            }
            call_void(lowerer, "zap_tls_set_sni_cert", args, true)
        }
        // tls.accept(listener, handshake_timeout=) (#2010): pad the optional
        // trailing handshake_timeout (ms, 0 = safe default) when omitted.
        "accept" => {
            let mut args = a;
            if args.len() < 2 {
                let z = lowerer.iconst(Ty::I64, 0);
                args.push(z);
            }
            call_ret(lowerer, "zap_tls_accept", args, Ty::Bytes, true)
        }
        // Throwing since #2012: `zap_tls_port` raises OSError(EBADF) on a closed
        // listener (and on a getsockname failure), so it must be an invoke to be
        // catchable inside `try`.
        "port" => call_ret(lowerer, "zap_tls_port", a, Ty::I64, true),
        "recv" => call_ret(lowerer, "zap_tls_recv", a, Ty::Ptr, true),
        // tls.reader(conn) -> net.Reader handle (#2017). Throwing: raises on a
        // non-TLS / closed handle. The IR type is the opaque GC pointer word
        // (`Ty::Bytes`, like the net reader handle), chosen so a reader stored in
        // a collection is not mis-typed.
        "reader" => call_ret(lowerer, "zap_tls_reader", a, Ty::Bytes, true),
        "send" => call_ret(lowerer, "zap_tls_send", a, Ty::I64, true),
        // Throwing since #1978: `zap_tls_close` raises ValueError when handed a
        // plaintext net handle (the reverse of net.close_conn's TLS guard), so it
        // must be an invoke to be catchable inside `try`.
        "close_conn" => call_void(lowerer, "zap_tls_close", a, true),
        "close_listener" => call_void(lowerer, "zap_tls_close_listener", a, false),
        "_test_server" => call_ret(lowerer, "zap_tls_test_server", a, Ty::I64, true),
        "_test_mtls_server" => call_ret(lowerer, "zap_tls_test_mtls_server", a, Ty::I64, true),
        _ => return Ok(None),
    }))
}
