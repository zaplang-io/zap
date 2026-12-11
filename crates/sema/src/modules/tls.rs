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

use super::{ModuleCheck, ModuleConst};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "tls", check };

/// The `tls` module's compile-time constant facet (#2020/#2022/#2024, epic
/// #2031): the policy constants the context-configuration surface takes are flat
/// module `int64` constants (`tls.CERT_REQUIRED`, `tls.TLS1_3`, …), mirroring the
/// `logging` level thresholds and `crypto` constants rather than a tier-1 enum
/// type (which carries no runtime value, note #2190) or a nested
/// `tls.TLSVersion.TLSv1_3` (Zap has no module-scoped enum-type surface). Each
/// value is a STABLE SEMANTIC integer owned by Zap; the runtime translates it to
/// the OpenSSL constant, so the ABI never depends on version-variable `SSL_OP_*`
/// / `X509_V_FLAG_*` macro values. See `PYTHON_DIFFERENCES.md`.
pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "tls",
    const_ty: |name| zapc_syntax::seam_sigs::tls_const_value(name).map(|_| Ty::Int64),
};

const CONN: Ty = Ty::TlsHandle(TlsHandleKind::Conn);
const CONTEXT: Ty = Ty::TlsHandle(TlsHandleKind::Context);
const LISTENER: Ty = Ty::TlsHandle(TlsHandleKind::Listener);
// #2026 wrap_bio: the memory-BIO TLS engine and its ciphertext buffers.
const OBJECT: Ty = Ty::TlsHandle(TlsHandleKind::Object);
const MEMBIO: Ty = Ty::TlsHandle(TlsHandleKind::MemBio);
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
    /// A plaintext `net.Socket` handle — the connected socket `tls.wrap_socket`
    /// upgrades to a `tls.Conn` (#2026). The one `tls.*` parameter that takes a
    /// `net` handle rather than a `tls` one.
    Socket,
    /// A `tls.SSLObject` — the memory-BIO TLS engine `tls.wrap_bio` produces
    /// (#2026), driven by `obj_do_handshake` / `obj_read` / `obj_write` /
    /// `obj_unwrap`.
    Object,
    /// A `tls.MemBio` — an in-memory ciphertext buffer feeding a `tls.SSLObject`
    /// (#2026).
    MemBio,
    /// A text argument — host / path / name / IP.
    Text,
    /// A payload: `str` or `bytes`/`bytearray` (binary data is wrapped with
    /// `bytes(...)`, the `net`/`PYTHON_DIFFERENCES.md` convention).
    Data,
    /// An integer — port / size / nanosecond deadline / a policy constant
    /// (`tls.CERT_REQUIRED`, a version, a verify-flag / option bitmask).
    Int,
    /// A boolean toggle (`check_hostname`), mirroring the `net` facet's `Flag`.
    Flag,
    /// An ordered `list[str]` — the ALPN protocol names, whose order is the
    /// client's preference order, so a dict (unspecified order, #1066) is wrong.
    StrList,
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
            P::Socket => matches!(t, Ty::NetHandle(zapc_sema_types::NetHandleKind::Socket)),
            P::Object => matches!(t, Ty::TlsHandle(TlsHandleKind::Object)),
            P::MemBio => matches!(t, Ty::TlsHandle(TlsHandleKind::MemBio)),
            P::Text => matches!(t, Ty::Str | Ty::StrView),
            P::Data => matches!(
                t,
                Ty::Str | Ty::StrView | Ty::Bytes | Ty::BytesView | Ty::ByteArray
            ),
            P::Int => t.is_int() || matches!(t, Ty::UntypedInt),
            P::Flag => matches!(t, Ty::Bool),
            P::StrList => matches!(t, Ty::List(inner) if matches!(**inner, Ty::Str | Ty::StrView)),
        }
    }

    /// The expected-type phrase used in the `ZAP4024` diagnostic.
    fn label(self) -> &'static str {
        match self {
            P::Conn => "a tls.Conn connection handle",
            P::Context => "a tls.Context handle",
            P::Listener => "a tls.Listener handle",
            P::Socket => "a net.Socket handle",
            P::Object => "a tls.SSLObject handle",
            P::MemBio => "a tls.MemBio handle",
            P::Text => "a str",
            P::Data => "a str or bytes payload",
            P::Int => "an int",
            P::Flag => "a bool",
            P::StrList => "a list[str]",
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
        // tls.create_default_context(purpose=, cafile=, capath=, cadata=) ->
        // tls.Context (#2022/#2024). `purpose` (tls.PURPOSE_SERVER_AUTH default,
        // or PURPOSE_CLIENT_AUTH for a server verifying clients) sets the context
        // role, enforced at connect/listen; the trailing string sources add CA
        // trust (a file, a hashed dir, or in-memory PEM) at construction. System
        // roots are preloaded. All arguments optional.
        "create_default_context" => {
            check_sig_opt(checker, method, args, span, &[Int, Text, Text, Text], 0);
            CONTEXT
        }
        // tls.SSLContext(purpose=) -> tls.Context (EMPTY trust store; trusts only
        // what is loaded). `purpose` sets the role as above. Argument optional.
        "SSLContext" => {
            check_sig_opt(checker, method, args, span, &[Int], 0);
            CONTEXT
        }
        // tls.load_verify_locations(ctx, cafile=, capath=, cadata=) -> adds CA
        // trust additively from a PEM bundle file, a hashed-cert directory, and/or
        // in-memory PEM text (`cadata`, #2022). At least one source is required
        // (a runtime ValueError otherwise).
        "load_verify_locations" => {
            check_sig_opt(checker, method, args, span, &[Context, Text, Text, Text], 1);
            Ty::Unit
        }
        // tls.load_cert_chain(ctx, certfile, keyfile=, password=) -> cert + key
        // (#2022). `password` decrypts an encrypted private key WITHOUT prompting
        // on the terminal; an encrypted key with a wrong/absent password RAISES.
        "load_cert_chain" => {
            check_sig_opt(checker, method, args, span, &[Context, Text, Text, Text], 2);
            Ty::Unit
        }
        // tls.listen(host, port, cert_path, key_path) -> tls.Listener (the
        // self-contained 4-arg form), OR tls.listen(host, port, ctx) -> the same,
        // using a prebuilt SERVER context (#2024). The context form is positional
        // (its 3rd argument is a tls.Context, not a path); a server role is
        // required at runtime. Both forms are kept.
        "listen" => {
            if args.len() == 3 {
                check_sig(checker, method, args, span, &[Text, Int, Context]);
            } else {
                check_sig(checker, method, args, span, &[Text, Int, Text, Text]);
            }
            LISTENER
        }
        // tls.set_minimum_version(ctx, version) / set_maximum_version(ctx, version)
        // -> clamp the negotiated protocol to [min, max] (#2020). `version` is a
        // tls.TLS1_2 / tls.TLS1_3 constant.
        "set_minimum_version" | "set_maximum_version" => {
            check_sig(checker, method, args, span, &[Context, Int]);
            Ty::Unit
        }
        // tls.set_ciphers(ctx, spec) -> restrict the TLS 1.2 (and earlier) cipher
        // list; set_ciphersuites(ctx, spec) -> the TLS 1.3 ciphersuite list
        // (#2020). An OpenSSL cipher string; an empty/invalid result RAISES.
        "set_ciphers" | "set_ciphersuites" => {
            check_sig(checker, method, args, span, &[Context, Text]);
            Ty::Unit
        }
        // tls.get_ciphers(ctx) -> list[str] of enabled cipher names (#2020).
        "get_ciphers" => {
            check_sig(checker, method, args, span, &[Context]);
            Ty::List(Box::new(Ty::Str))
        }
        // tls.set_alpn_protocols(ctx, ["h2", "http/1.1"]) -> offer/select these
        // ALPN protocols IN PREFERENCE ORDER (#2020/#2024). An ORDERED list[str],
        // never a dict (dict order is unspecified, #1066). On a client context the
        // list is offered; on a server context it is the selection priority.
        "set_alpn_protocols" => {
            check_sig(checker, method, args, span, &[Context, StrList]);
            Ty::Unit
        }
        // tls.set_check_hostname(ctx, on) -> toggle peer-hostname verification
        // (#2020). Independent of the chain verify mode, but Python's guard holds:
        // turning it on while verify_mode is CERT_NONE (or setting CERT_NONE while
        // it is on) RAISES ValueError at runtime.
        "set_check_hostname" => {
            check_sig(checker, method, args, span, &[Context, Flag]);
            Ty::Unit
        }
        // tls.set_verify_mode(ctx, tls.CERT_REQUIRED) -> chain-verification mode
        // (#2020). get_verify_mode(ctx) -> the current mode as an int.
        "set_verify_mode" => {
            check_sig(checker, method, args, span, &[Context, Int]);
            Ty::Unit
        }
        "get_verify_mode" => {
            check_sig(checker, method, args, span, &[Context]);
            Ty::Int64
        }
        // tls.set_verify_flags(ctx, tls.VERIFY_CRL_CHECK_LEAF) -> extra X.509
        // verification flags, including CRL checking (#2020/#2022). The CRLs
        // themselves are loaded via load_verify_locations / cadata.
        "set_verify_flags" => {
            check_sig(checker, method, args, span, &[Context, Int]);
            Ty::Unit
        }
        // tls.set_options(ctx, tls.OP_NO_COMPRESSION | ...) -> OR protocol option
        // bits into the context (#2020).
        "set_options" => {
            check_sig(checker, method, args, span, &[Context, Int]);
            Ty::Unit
        }
        // tls.set_session_reuse(ctx, on) (#2406): enable/disable per-context
        // client session resumption (an abbreviated handshake on reconnect to
        // the same server). A client-context feature; observe the result on a
        // conn with tls.session_reused.
        "set_session_reuse" => {
            check_sig(checker, method, args, span, &[Context, Flag]);
            Ty::Unit
        }
        // tls.selected_alpn_protocol(conn) -> the negotiated ALPN protocol name,
        // or "" if none was agreed (#2020). Takes a connection, not a context.
        "selected_alpn_protocol" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Str
        }
        // ---- #2019 peer / connection inspection (on a tls.Conn) ----
        // tls.getpeercert(conn) -> an ORDERED tuple of the negotiated peer
        // certificate's fields (subject, issuer, subject_alt_name, not_before,
        // not_after, serial_number, version). subject/issuer are RFC4514 DN
        // strings, subject_alt_name an ordered list[str] of "DNS:x"/"IP:x", the
        // times OpenSSL text form, serial_number an uppercase hex string, and
        // version an int. A tuple (not CPython's nested dict): the shape is
        // fixed and ordered, and Zap dict iteration order is unspecified
        // (#1066). Raises if the peer presented no certificate.
        "getpeercert" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Tuple(vec![
                Ty::Str,                     // subject (RFC4514 DN)
                Ty::Str,                     // issuer (RFC4514 DN)
                Ty::List(Box::new(Ty::Str)), // subject_alt_name
                Ty::Str,                     // not_before
                Ty::Str,                     // not_after
                Ty::Str,                     // serial_number (hex)
                Ty::Int64,                   // version
            ])
        }
        // tls.getpeercert_der(conn) -> bytes (CPython binary_form=True): the peer
        // certificate in DER. Empty bytes when the peer presented none.
        "getpeercert_der" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Bytes
        }
        // tls.version(conn) -> str: the negotiated protocol ("TLSv1.3"), "" if
        // no handshake completed.
        "version" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Str
        }
        // tls.cipher(conn) -> (name, protocol, bits): the negotiated cipher's
        // OpenSSL name, the protocol it belongs to, and its symmetric key bits.
        "cipher" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Tuple(vec![Ty::Str, Ty::Str, Ty::Int64])
        }
        // tls.session_reused(conn) -> bool (#2019/#2406): whether this handshake
        // reused a cached TLS session (an abbreviated handshake).
        "session_reused" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Bool
        }
        // tls.server_hostname(conn) -> str: the SNI name — client side the name
        // dialed, server side the name the client requested; "" if none.
        "server_hostname" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::Str
        }
        // tls.get_verified_chain(conn) -> list[str]: the verified peer chain as
        // PEM strings, leaf first (empty if verification was off).
        "get_verified_chain" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::List(Box::new(Ty::Str))
        }
        // ---- #2026 connection upgrade ----
        // tls.wrap_socket(sock, server_hostname="", ctx=, server_side=False,
        // timeout=0) -> tls.Conn: upgrade a connected net.Socket to TLS in
        // place (STARTTLS / proxy-CONNECT / connect-one-name-verify-another). A
        // client upgrade needs server_hostname or ctx; server_side=True needs a
        // server ctx. The old net.Socket becomes unusable after the upgrade
        // (any net.* on it raises). timeout (ms, 0 = none) bounds the client
        // handshake.
        "wrap_socket" => {
            check_sig_opt(
                checker,
                method,
                args,
                span,
                &[Socket, Text, Context, Flag, Int],
                1,
            );
            CONN
        }
        // tls.unwrap(conn) -> net.Socket: the reverse — send close_notify and
        // hand the plaintext socket back. The tls.Conn becomes unusable after.
        "unwrap" => {
            check_sig(checker, method, args, span, &[Conn]);
            Ty::NetHandle(zapc_sema_types::NetHandleKind::Socket)
        }
        // ---- #2026 wrap_bio / SSLObject (TLS over a memory transport) ----
        // tls.membio() -> tls.MemBio: a fresh in-memory ciphertext buffer.
        "membio" => {
            check_sig(checker, method, args, span, &[]);
            MEMBIO
        }
        // tls.membio_write(bio, data) -> int: append bytes, returning the count.
        "membio_write" => {
            check_sig(checker, method, args, span, &[MemBio, Data]);
            Ty::Int64
        }
        // tls.membio_read(bio, n) -> bytes: pull up to n bytes out.
        "membio_read" => {
            check_sig(checker, method, args, span, &[MemBio, Int]);
            Ty::Bytes
        }
        // tls.membio_pending(bio) -> int: bytes currently buffered.
        "membio_pending" => {
            check_sig(checker, method, args, span, &[MemBio]);
            Ty::Int64
        }
        // tls.membio_write_eof(bio): signal no more data (empty read -> EOF).
        "membio_write_eof" => {
            check_sig(checker, method, args, span, &[MemBio]);
            Ty::Unit
        }
        // tls.wrap_bio(incoming, outgoing, server_side=False, server_hostname="",
        // ctx=) -> tls.SSLObject: a TLS engine over two memory BIOs (TLS on a
        // non-socket transport). A server engine needs a server ctx; a client
        // engine with a server_hostname checks the peer identity.
        "wrap_bio" => {
            check_sig_opt(
                checker,
                method,
                args,
                span,
                &[MemBio, MemBio, Flag, Text, Context],
                2,
            );
            OBJECT
        }
        // tls.obj_do_handshake(o): one handshake step; raises
        // tls.SSLWantReadError / SSLWantWriteError until enough is pumped.
        "obj_do_handshake" => {
            check_sig(checker, method, args, span, &[Object]);
            Ty::Unit
        }
        // tls.obj_read(o, n) -> bytes (empty on a clean close); obj_write(o,
        // data) -> int. Both raise the want signals when the BIOs need pumping.
        "obj_read" => {
            check_sig(checker, method, args, span, &[Object, Int]);
            Ty::Bytes
        }
        "obj_write" => {
            check_sig(checker, method, args, span, &[Object, Data]);
            Ty::Int64
        }
        // tls.obj_unwrap(o): begin/continue the TLS shutdown; raises the want
        // signals until the bidirectional close_notify exchange completes.
        "obj_unwrap" => {
            check_sig(checker, method, args, span, &[Object]);
            Ty::Unit
        }
        // ---- #2019 module-level certificate helpers ----
        // tls.get_server_certificate(host, port, timeout=) -> str: probe-dial
        // host:port WITHOUT verification and return the server's leaf cert as
        // PEM (CPython ssl.get_server_certificate). `timeout` ms optional.
        "get_server_certificate" => {
            check_sig_opt(checker, method, args, span, &[Text, Int, Int], 2);
            Ty::Str
        }
        // tls.DER_cert_to_PEM_cert(der) -> str: one DER certificate re-encoded
        // as PEM text.
        "DER_cert_to_PEM_cert" => {
            check_sig(checker, method, args, span, &[Data]);
            Ty::Str
        }
        // tls.PEM_cert_to_DER_cert(pem) -> bytes: the first certificate in a PEM
        // string as DER.
        "PEM_cert_to_DER_cert" => {
            check_sig(checker, method, args, span, &[Text]);
            Ty::Bytes
        }
        // tls.cert_time_to_seconds(s) -> int: parse a certificate time string
        // ("Jan  1 00:00:00 2025 GMT") to Unix seconds (UTC).
        "cert_time_to_seconds" => {
            check_sig(checker, method, args, span, &[Text]);
            Ty::Int64
        }
        // tls.set_default_verify_paths(ctx) / load_default_certs(ctx) -> load the
        // system default trust store into the context (#2022). Useful on a bare
        // tls.SSLContext() that starts with an empty store.
        "set_default_verify_paths" | "load_default_certs" => {
            check_sig(checker, method, args, span, &[Context]);
            Ty::Unit
        }
        // tls.get_ca_certs(ctx) -> list[str] of the trusted CA certificates as PEM
        // text (#2022). cert_store_stats(ctx) -> dict[str, int] with the trust
        // store's "x509" / "x509_ca" / "crl" counts.
        "get_ca_certs" => {
            check_sig(checker, method, args, span, &[Context]);
            Ty::List(Box::new(Ty::Str))
        }
        "cert_store_stats" => {
            check_sig(checker, method, args, span, &[Context]);
            Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Int64))
        }
        // tls.set_sni_cert(ctx, servername, certfile, keyfile=) -> register a
        // per-name server certificate so a server context can present different
        // certificates by SNI name (#2024). A per-name certificate TABLE rather
        // than a user callback (the first-cut choice). keyfile defaults to the
        // cert file.
        "set_sni_cert" => {
            check_sig_opt(checker, method, args, span, &[Context, Text, Text, Text], 3);
            Ty::Unit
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
