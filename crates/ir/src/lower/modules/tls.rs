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
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "tls", lower };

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
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        "connect_resolved" => call_ret(lowerer, "zap_tls_connect_resolved", a, Ty::Bytes, true),
        "connect_insecure" => call_ret(lowerer, "zap_tls_connect_insecure", a, Ty::Bytes, true),
        // TLS client contexts (#560): constructors return an opaque handle; the
        // loaders mutate the context and return unit. The optional trailing string
        // argument (capath / keyfile) is padded with "" for the fixed-arity symbol.
        "create_default_context" => {
            call_ret(lowerer, "zap_tls_create_default_context", a, Ty::Ptr, true)
        }
        "SSLContext" => call_ret(lowerer, "zap_tls_ssl_context", a, Ty::Ptr, true),
        "load_verify_locations" => {
            let mut args = a;
            if args.len() == 2 {
                let e = empty_str(lowerer);
                args.push(e);
            }
            call_void(lowerer, "zap_tls_load_verify_locations", args, true)
        }
        "load_cert_chain" => {
            let mut args = a;
            if args.len() == 2 {
                let e = empty_str(lowerer);
                args.push(e);
            }
            call_void(lowerer, "zap_tls_load_cert_chain", args, true)
        }
        "listen" => call_ret(lowerer, "zap_tls_listen", a, Ty::Bytes, true),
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
