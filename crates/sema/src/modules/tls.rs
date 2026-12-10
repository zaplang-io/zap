//! `tls` module — sema facet (tickets #147, #488, #560; D-0062, D-0093, D-0143).
//!
//! A TLS **client** over a `net`-style TCP connection, backed by system OpenSSL
//! (`-lssl -lcrypto`): `connect`/`connect_insecure` perform the TCP connect and
//! the TLS handshake (SNI, TLS 1.2/1.3) and return a TLS connection handle, then
//! `send`/`recv` encrypt/decrypt over it and `close_conn` shuts it down.
//! `connect` verifies the certificate chain against the system trust store AND
//! the hostname by default; `connect_insecure` is the loudly-named opt-out.
//!
//! Since #2013 the TLS contexts, listeners and connections are DISTINCT opaque
//! handle types ([`Ty::TlsHandle`]), modelled on the `net` socket handles
//! (#1977): a connection is `tls.Conn`, a configuration context is `tls.Context`
//! and a listener is `tls.Listener`. They were all typed `bytes`, so a wrong
//! object or argument reached the runtime unchecked (the runtime casts the value
//! to `ZapTls` / `ZapTlsListener` / `ZapTlsCtx`, and e.g. passing a `bytes` as a
//! context segfaulted inside `SSL_CTX_up_ref`). Every argument is now checked
//! against its declared kind, and cross-kind misuse (a context where a
//! connection is expected, or vice versa) is a compile error. A `tls.Conn` still
//! flows through the `net` transport-seam calls (timeouts/deadlines/address
//! queries) and the `http` client that share a connection handle (those widen
//! their handle argument to accept it), closing the net/tls typing asymmetry the
//! net epic (#2000) flagged. The lowering still emits the one GC pointer word, so
//! IR / codegen / GC-rooting are unchanged.
//!
//! The TLS **server** (#488, D-0093): `listen(host, port, cert_path, key_path)`
//! loads a cert+key from disk into a server context and binds, `accept(listener)`
//! runs the server-side handshake and yields a `tls.Conn`, `port(listener)`
//! reports the bound port, and `close_listener(listener)` closes the listener.
//! `_test_server` / `_test_mtls_server` are internal test scaffolds (#1971), not
//! stable API.
//!
//! TLS **client contexts** (#560, D-0143) mirror Python's `ssl` module for
//! per-connection trust configuration: `create_default_context()` (system roots
//! preloaded) and `SSLContext()` (empty trust store) build a `tls.Context`,
//! `load_verify_locations(ctx, cafile[, capath])` adds CA trust additively and
//! `load_cert_chain(ctx, certfile[, keyfile])` adds a client cert/key for mutual
//! TLS, and `connect(host, port, ctx)` dials with that context.

use zapc_diag::ErrorCode;
use zapc_sema_types::TlsHandleKind;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "tls", check };

const CONN: Ty = Ty::TlsHandle(TlsHandleKind::Conn);
const CONTEXT: Ty = Ty::TlsHandle(TlsHandleKind::Context);
const LISTENER: Ty = Ty::TlsHandle(TlsHandleKind::Listener);
// #2017: tls.reader(conn) returns the shared `net.Reader` handle, so
// net.readline / net.read_exact read a TLS connection through the same reader.
const READER: Ty = Ty::NetHandle(zapc_sema_types::NetHandleKind::Reader);

/// The kind of value a `tls` parameter accepts (#2013), mirroring the `net`
/// facet's `P` enum (#1977). A supplied argument whose inferred type does not
/// match is a `ZAP4024` compile error. `Unknown` always passes — an erased value
/// (generic / `Any` / an upstream error) is never second-guessed.
#[derive(Clone, Copy)]
enum P {
    /// A TLS connection handle (`tls.Conn`).
    Conn,
    /// A TLS configuration context handle (`tls.Context`).
    Context,
    /// A TLS listener handle (`tls.Listener`).
    Listener,
    /// A text argument — host / path / name / IP.
    Text,
    /// A payload: `str` or `bytes`/`bytearray` (binary data is wrapped with
    /// `bytes(...)`, the `net`/`PYTHON_DIFFERENCES.md` convention).
    Data,
    /// An integer — port / size / nanosecond deadline.
    Int,
}

impl P {
    /// Whether `t` is acceptable for this parameter kind. `Unknown` always
    /// passes. The handle kinds compare exactly (no cross-kind coercion).
    fn accepts(self, t: &Ty) -> bool {
        if matches!(t, Ty::Unknown) {
            return true;
        }
        match self {
            P::Conn => matches!(t, Ty::TlsHandle(TlsHandleKind::Conn)),
            P::Context => matches!(t, Ty::TlsHandle(TlsHandleKind::Context)),
            P::Listener => matches!(t, Ty::TlsHandle(TlsHandleKind::Listener)),
            P::Text => matches!(t, Ty::Str | Ty::StrView),
            P::Data => matches!(
                t,
                Ty::Str | Ty::StrView | Ty::Bytes | Ty::BytesView | Ty::ByteArray
            ),
            P::Int => t.is_int() || matches!(t, Ty::UntypedInt),
        }
    }

    /// The expected-type phrase used in the `ZAP4024` diagnostic.
    fn label(self) -> &'static str {
        match self {
            P::Conn => "a tls.Conn connection handle",
            P::Context => "a tls.Context handle",
            P::Listener => "a tls.Listener handle",
            P::Text => "a str",
            P::Data => "a str or bytes payload",
            P::Int => "an int",
        }
    }
}

/// Check a `tls` call against its positional parameter kinds (#2013): the arity
/// (ZAP4025, same wording as the shared `expect_argc`) and each argument's type
/// (ZAP4024). EVERY argument is inferred — including extras beyond the signature
/// — so argument expressions are type-checked regardless of arity.
fn check_sig(checker: &mut Checker, method: &str, args: &[Arg], span: Span, params: &[P]) {
    check_sig_opt(checker, method, args, span, params, params.len());
}

/// Like [`check_sig`] but the first `required` parameters are mandatory and the
/// rest are optional trailing arguments (`connect(host, port, ctx)`, the
/// optional `capath` / `keyfile`). The accepted count is `required..=params.len()`.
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
                "tls.{method}() takes {accepted} argument(s), found {}",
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
                        "tls.{method}() argument {} must be {}, found {}",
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
        // tls.connect(host, port) -> tls.Conn (chain + hostname verification
        // against the system trust store ON). tls.connect(host, port, ctx) ->
        // same, using a TLS client context (#560); SNI/hostname still checked.
        // tls.connect(host, port, ctx=, timeout=) (#2010): `timeout` (ms, 0 =
        // none) bounds the TCP connect + handshake. `ctx` stays an optional
        // interior positional (its SeamDefault::None binds the no-context dial
        // when only `timeout=` is supplied).
        "connect" => {
            check_sig_opt(checker, method, args, span, &[Text, Int, Context, Int], 2);
            CONN
        }
        // tls.connect_insecure(host, port) -> tls.Conn, verification OFF (opt-in).
        "connect_insecure" => {
            check_sig(checker, method, args, span, &[Text, Int]);
            CONN
        }
        // Internal bounded dial with a pre-resolved IP (#2010 will expose the
        // public timeout surface): connect_resolved(host, ip, port, deadline_ns).
        "connect_resolved" => {
            check_sig(checker, method, args, span, &[Text, Text, Int, Int]);
            CONN
        }
        // tls.create_default_context() -> tls.Context (system roots preloaded).
        // tls.SSLContext() -> tls.Context (EMPTY trust store).
        "create_default_context" | "SSLContext" => {
            check_sig(checker, method, args, span, &[]);
            CONTEXT
        }
        // tls.load_verify_locations(ctx, cafile[, capath]) -> adds CA trust.
        "load_verify_locations" => {
            check_sig_opt(checker, method, args, span, &[Context, Text, Text], 2);
            Ty::Unit
        }
        // tls.load_cert_chain(ctx, certfile[, keyfile]) -> client cert + key.
        "load_cert_chain" => {
            check_sig_opt(checker, method, args, span, &[Context, Text, Text], 2);
            Ty::Unit
        }
        // tls.listen(host, port, cert_path, key_path) -> tls.Listener.
        "listen" => {
            check_sig(checker, method, args, span, &[Text, Int, Text, Text]);
            LISTENER
        }
        // tls.accept(listener, handshake_timeout=) -> tls.Conn (#2010). The
        // handshake is deferred to the conn's first I/O (lazy), so one stalled
        // peer never blocks accept; `handshake_timeout` (ms, 0 = a safe default)
        // bounds that deferred handshake.
        "accept" => {
            check_sig_opt(checker, method, args, span, &[Listener, Int], 1);
            CONN
        }
        // tls.port(listener) -> int64 (bound local port; resolves an ephemeral 0).
        "port" => {
            check_sig(checker, method, args, span, &[Listener]);
            Ty::Int64
        }
        // tls.recv(conn, n) -> str (up to n decrypted bytes; empty on EOF; a
        // negative n is a ValueError). Binary-safe buffered reads go through
        // tls.reader + net.readline / net.read_exact (which return bytes).
        "recv" => {
            check_sig(checker, method, args, span, &[Conn, Int]);
            Ty::Str
        }
        // tls.reader(conn) -> net.Reader (#2017): a buffered reader over the TLS
        // connection, consumed by net.readline / net.read_exact — the same reader
        // surface as net, so binary-safe line / exact-length reads work on TLS.
        "reader" => {
            check_sig(checker, method, args, span, &[Conn]);
            READER
        }
        // tls.send(conn, data) -> int64 (plaintext bytes written).
        "send" => {
            check_sig(checker, method, args, span, &[Conn, Data]);
            Ty::Int64
        }
        // `close` is the reserved channel-close token, so a TLS close is spelled
        // `tls.close_conn` / `tls.close_listener` (mirrors `net`).
        "close_conn" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Unit
        }
        "close_listener" => {
            check_sig(checker, method, args, span, &[Listener]);
            Ty::Unit
        }
        // Internal test scaffolds (#1971): not stable API. Their handle arguments
        // are plain paths, so they are typed positionally like the public surface.
        "_test_server" => {
            check_sig(checker, method, args, span, &[]);
            Ty::Int64
        }
        "_test_mtls_server" => {
            check_sig(checker, method, args, span, &[Text, Text, Text]);
            Ty::Int64
        }
        _ => return None,
    })
}
