//! `http` module — sema facet (ticket #104, D-0056).
//!
//! HTTP/1.1 over the `net` TCP sockets: a plaintext client (`get`/`post`/
//! `request`, each also taking an optional trailing `dict[str,str]` of request
//! headers — #280 — and returning an opaque response handle with
//! `status`/`body`/`header` accessors). The client follows 3xx redirects by
//! default (#987, D-0222). The server-side helpers (`read_request` parses a
//! request off a connection into an opaque request handle with
//! `method`/`path`/`req_version`/`req_header`/`req_headers`/`req_body`
//! accessors; `respond` writes a response). Response/request handles and the
//! `net`/`tls` connection are opaque GC objects typed as `bytes` (the
//! `crypto`/`sync` pattern).
//!
//! Argument types are checked here (zaplang-io/zap#1990): every positional and
//! keyword argument is verified against the function's signature, so a wrongly
//! typed value — an `int` URL, a `str` where a dict of headers is expected, a
//! `str` status code, a non-handle where a response/request/connection is
//! expected — is a compile-time error instead of reaching the runtime (where a
//! scalar mismatch fails LLVM verification and a pointer mismatch reads the wrong
//! object). Response and request handles are still typed `bytes` for now; giving
//! them distinct nominal types (`Response`/`Request`) so a `bytes` value cannot
//! masquerade as a handle, and whether those types carry methods, is the design
//! decision recorded in `decisions/stdlib/1990-http-argument-types.md` — a
//! follow-up slice that #1998/#1999/#2001 build on.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::seam_sigs::seam_method_params;
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{expr_span, Checker, Ty};

/// The expected shape of an `http` argument. `Handle` is the opaque `bytes`
/// response/request/connection handle (a distinct nominal type is #1990's
/// follow-up); `Body` accepts `str` or `bytes`; `Headers` accepts a
/// `dict[str, str]` (an empty / unknown-valued dict included).
#[derive(Clone, Copy)]
enum ArgKind {
    Str,
    Int,
    Bool,
    Handle,
    /// An `io.Reader` handle (#1805): `request_from`'s body source and
    /// `close_reader`'s argument.
    Reader,
    Body,
    Headers,
    /// `respond`'s headers argument (#1998): a `dict[str, str]` **or** a
    /// `list[(str, str)]` of pairs — the list form carries order + duplicates so
    /// a response can repeat a header (e.g. two `Set-Cookie`).
    RepeatableHeaders,
}

/// A `(str, str)` tuple element — the shape of one entry of a repeatable
/// `list[(str, str)]` headers argument. `{}`-ish unknowns are accepted.
fn is_str_pair(t: &Ty) -> bool {
    match t {
        Ty::Unknown => true,
        Ty::Tuple(fields) => fields.len() == 2 && fields.iter().all(is_str_like),
        _ => false,
    }
}

fn is_str_like(t: &Ty) -> bool {
    matches!(t, Ty::Str | Ty::StrView | Ty::Unknown)
}

fn is_int_like(t: &Ty) -> bool {
    matches!(
        t,
        Ty::Int64
            | Ty::Int32
            | Ty::Int16
            | Ty::Int8
            | Ty::Uint64
            | Ty::Uint32
            | Ty::Uint16
            | Ty::Uint8
            | Ty::UntypedInt
            | Ty::Unknown
    )
}

fn kind_accepts(kind: ArgKind, t: &Ty) -> bool {
    match kind {
        ArgKind::Str => is_str_like(t),
        ArgKind::Int => is_int_like(t),
        ArgKind::Bool => matches!(t, Ty::Bool | Ty::Unknown),
        // A response/request handle (http's own, still `bytes`), a TLS
        // connection (`tls.Conn` since #2013, previously `bytes`), or a plaintext
        // `net` connection (`net.Socket` since #1977 — http accepts BOTH
        // transports through one connection argument). A `net.Listener` /
        // `tls.Listener` is deliberately NOT accepted: http operates on a
        // connection, never a listener.
        ArgKind::Handle => matches!(
            t,
            Ty::Bytes
                | Ty::BytesView
                | Ty::NetHandle(zapc_sema_types::NetHandleKind::Socket)
                | Ty::TlsHandle(zapc_sema_types::TlsHandleKind::Conn)
                | Ty::Unknown
        ),
        ArgKind::Reader => matches!(
            t,
            Ty::IoHandle(zapc_sema_types::IoHandleKind::Reader) | Ty::Unknown
        ),
        ArgKind::Body => {
            matches!(
                t,
                Ty::Str | Ty::StrView | Ty::Bytes | Ty::BytesView | Ty::Unknown
            )
        }
        // A dict with a `str`-ish (or not-yet-known) value type; `{}` carries an
        // unknown value type and is accepted. A non-dict (e.g. a `str` passed as
        // the headers map) or a dict with a non-`str` value is rejected.
        ArgKind::Headers => match t {
            Ty::Unknown => true,
            Ty::Dict(_, v) => is_str_like(v),
            _ => false,
        },
        // A dict[str, str] (as Headers) OR a list[(str, str)] of pairs (#1998).
        ArgKind::RepeatableHeaders => match t {
            Ty::Unknown => true,
            Ty::Dict(_, v) => is_str_like(v),
            Ty::List(elem) => is_str_pair(elem),
            _ => false,
        },
    }
}

fn kind_name(kind: ArgKind) -> &'static str {
    match kind {
        ArgKind::Str => "str",
        ArgKind::Int => "int64",
        ArgKind::Bool => "bool",
        ArgKind::Handle => "a response/request/connection handle (bytes)",
        ArgKind::Reader => "an io.Reader (io.reader(fd) / http.body_reader)",
        ArgKind::Body => "str or bytes",
        ArgKind::Headers => "dict[str, str]",
        ArgKind::RepeatableHeaders => "dict[str, str] or list[(str, str)]",
    }
}

/// Check arity (`min..=kinds.len()`) and the type of each argument against
/// `kinds`, inferring every argument exactly once. A keyword argument whose name
/// does not match the parameter at its position is left to the seam binder (it
/// already diagnoses an unknown keyword / wrong slot), so it is not type-checked
/// here. A bare `None` is left to the binder's optional handling.
fn check_http(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    min: usize,
    kinds: &[ArgKind],
    span: Span,
) {
    let max = kinds.len();
    if !(min..=max).contains(&args.len()) {
        let accepted = if min == max {
            min.to_string()
        } else {
            format!("{min} to {max}")
        };
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "http.{method}() takes {accepted} argument(s), found {}",
                args.len()
            ),
            span,
        );
    }
    let params = seam_method_params("http", method);
    for (index, arg) in args.iter().enumerate() {
        let actual = checker.infer(&arg.value);
        let Some(kind) = kinds.get(index) else {
            continue;
        };
        if let Some(name) = arg.name.as_deref() {
            if params.and_then(|p| p.get(index)) != Some(&name) {
                continue; // a keyword the binder places elsewhere / rejects
            }
        }
        if matches!(arg.value, Expr::None(_)) {
            continue; // optional handling is the binder's
        }
        if !kind_accepts(*kind, &actual) {
            let (code, label) = match arg.name.as_deref() {
                Some(name) => (ErrorCode::ZAP4022, format!("keyword argument '{name}'")),
                None => (ErrorCode::ZAP4021, format!("argument {}", index + 1)),
            };
            checker.error(
                code,
                format!(
                    "{label} to 'http.{method}' has type {}, expected {}",
                    actual.display(),
                    kind_name(*kind),
                ),
                expr_span(&arg.value),
            );
        }
    }
}

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "http",
    check,
};

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    use ArgKind::{Body, Bool, Handle, Headers, Int, Reader, RepeatableHeaders, Str};
    Some(match method {
        // --- client ---------------------------------------------------------
        // http.get(url[, headers], timeout=ms) -> response handle (#986/#280).
        "get" => {
            check_http(
                checker,
                method,
                args,
                1,
                &[Str, RepeatableHeaders, Int],
                span,
            );
            Ty::Bytes
        }
        // http.post(url, body[, headers], timeout=ms) -> response handle.
        "post" => {
            check_http(
                checker,
                method,
                args,
                2,
                &[Str, Body, RepeatableHeaders, Int],
                span,
            );
            Ty::Bytes
        }
        // http.request(method, url[, body][, headers], timeout=ms) -> response
        // handle. The body is optional (#2002): `http.request("DELETE", url)` is
        // a legal 2-argument call. `body` carries a `SeamDefault::Str("")` so a
        // keyword-only `timeout`/`headers` still leaves a filled body slot, and
        // the all-positional 2-argument form is completed in lowering.
        "request" => {
            check_http(
                checker,
                method,
                args,
                2,
                &[Str, Str, Body, RepeatableHeaders, Int],
                span,
            );
            Ty::Bytes
        }
        // http.put(url, body[, headers], timeout=ms) -> response handle (#2002).
        // A body-bearing verb, like `post`; lowering routes it through the
        // shared `request` runtime path with a constant method.
        "put" | "patch" => {
            check_http(
                checker,
                method,
                args,
                2,
                &[Str, Body, RepeatableHeaders, Int],
                span,
            );
            Ty::Bytes
        }
        // http.delete/head/options(url[, headers], timeout=ms) -> response handle
        // (#2002). Bodiless verbs, like `get`.
        "delete" | "head" | "options" => {
            check_http(
                checker,
                method,
                args,
                1,
                &[Str, RepeatableHeaders, Int],
                span,
            );
            Ty::Bytes
        }
        // http.status(resp) -> int64
        "status" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Int64
        }
        // http.body(resp) -> str (raw response body as text; no UTF-8 validation).
        "body" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Str
        }
        // http.body_bytes(resp) -> bytes (#2001): the response body as raw bytes,
        // with a byte-accurate `len()` (the `str` accessor's `len()` counts code
        // points, so a body with bytes >= 0x80 reports fewer). Same underlying
        // buffer as `body`, retyped `bytes` — binary payloads (images, gzip,
        // embedded NUL) survive intact.
        "body_bytes" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Bytes
        }
        // http.header(resp, name) -> str (repeats joined with ", "; "" absent)
        "header" => {
            check_http(checker, method, args, 2, &[Handle, Str], span);
            Ty::Str
        }
        // http.header_opt(resp, name) -> str? (#1999): None absent, Some(joined)
        // present — distinguishes an absent header from an empty one.
        "header_opt" => {
            check_http(checker, method, args, 2, &[Handle, Str], span);
            Ty::Optional(Box::new(Ty::Str))
        }
        // http.header_all(resp, name) -> list[str] (#1999, get_all parity).
        "header_all" => {
            check_http(checker, method, args, 2, &[Handle, Str], span);
            Ty::List(Box::new(Ty::Str))
        }
        // http.final_url(resp) -> str (#987)
        "final_url" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Str
        }
        // http.redirects(resp) -> list[str] (#987)
        "redirects" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::List(Box::new(Ty::Str))
        }
        // http.headers(resp) -> list[(str, str)] (#989)
        "headers" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::List(Box::new(Ty::Tuple(vec![Ty::Str, Ty::Str])))
        }
        // http.parse_set_cookie(value) -> Cookie (#989)
        "parse_set_cookie" => {
            check_http(checker, method, args, 1, &[Str], span);
            Ty::Named("Cookie".to_string(), vec![])
        }
        // http.url(host, port, path) -> "http://host:port/path"
        "url" => {
            check_http(checker, method, args, 3, &[Str, Int, Str], span);
            Ty::Str
        }
        // --- server ---------------------------------------------------------
        // http.read_request(conn) -> request handle
        "read_request" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Bytes
        }
        // http.method(req) -> str
        "method" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Str
        }
        // http.path(req) -> str
        "path" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Str
        }
        // http.req_header(req, name) -> str (repeats joined with ", "; "" absent)
        "req_header" => {
            check_http(checker, method, args, 2, &[Handle, Str], span);
            Ty::Str
        }
        // http.req_header_opt(req, name) -> str? (#1999), server twin of header_opt.
        "req_header_opt" => {
            check_http(checker, method, args, 2, &[Handle, Str], span);
            Ty::Optional(Box::new(Ty::Str))
        }
        // http.req_header_all(req, name) -> list[str] (#1999), server twin of header_all.
        "req_header_all" => {
            check_http(checker, method, args, 2, &[Handle, Str], span);
            Ty::List(Box::new(Ty::Str))
        }
        // http.req_headers(req) -> list[(str, str)] (#960, D-0197)
        "req_headers" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::List(Box::new(Ty::Tuple(vec![Ty::Str, Ty::Str])))
        }
        // http.req_body(req) -> str
        "req_body" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Str
        }
        // http.req_body_bytes(req) -> bytes (#2001): the request body as raw
        // bytes, byte-accurate `len()`. The server twin of `body_bytes`.
        "req_body_bytes" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Bytes
        }
        // http.req_version(req) -> str
        "req_version" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Str
        }
        // http.respond(conn, status, body[, headers]) -> unit (#279). The headers
        // argument accepts a dict[str, str] or a list[(str, str)] of pairs
        // (#1998): the list form repeats a header (e.g. multiple Set-Cookie).
        "respond" => {
            check_http(
                checker,
                method,
                args,
                3,
                &[Handle, Int, Body, RepeatableHeaders],
                span,
            );
            Ty::Unit
        }
        // http.parse_cookie(value) -> list[(str, str)] (#1998): parse a request
        // Cookie header "k=v; k2=v2" into its pairs (order + duplicates kept).
        "parse_cookie" => {
            check_http(checker, method, args, 1, &[Str], span);
            Ty::List(Box::new(Ty::Tuple(vec![Ty::Str, Ty::Str])))
        }
        // Streaming / incremental server responses (#2374). begin_response writes
        // the head and returns an opaque writer handle (sema-typed bytes, like the
        // other handles); write_chunk streams a body piece; end_response finishes.
        // http.begin_response(conn, status[, headers]) -> writer handle. The
        // headers argument is a dict[str, str] or a list[(str, str)] of pairs
        // (repeatable headers), like http.respond.
        "begin_response" => {
            check_http(
                checker,
                method,
                args,
                2,
                &[Handle, Int, RepeatableHeaders],
                span,
            );
            Ty::Bytes
        }
        // http.write_chunk(writer, piece) -> unit: stream one body piece.
        "write_chunk" => {
            check_http(checker, method, args, 2, &[Handle, Body], span);
            Ty::Unit
        }
        // http.end_response(writer) -> unit: finish the streamed body.
        "end_response" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Unit
        }
        // http.keep_alive(req) -> bool (#2374): should the connection be kept
        // alive after this request (drives a keep-alive accept loop)?
        "keep_alive" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Bool
        }
        // http.send_error(conn, status[, message]) -> unit (#2373): write a
        // framed plain-text error reply over `conn`. `message` is an optional
        // trailing explanatory string; the default body is the status + reason.
        "send_error" => {
            check_http(checker, method, args, 2, &[Handle, Int, Str], span);
            Ty::Unit
        }
        // http.set_cookie(name, value, domain="", path="", expires="",
        // max_age=<absent>, secure=False, http_only=False, same_site="") -> str
        // (#2376): format one Set-Cookie value with attributes (a pure formatter,
        // no I/O), to drop into a Set-Cookie pair of `http.respond`'s list form.
        // name/value are required; the attributes are keyword-bound with defaults.
        "set_cookie" => {
            check_http(
                checker,
                method,
                args,
                2,
                &[Str, Str, Str, Str, Str, Int, Bool, Bool, Str],
                span,
            );
            Ty::Str
        }
        // http.peer_address(conn) -> str (#2003): the peer as "ip:port".
        "peer_address" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Str
        }
        // --- streaming (#2366) ----------------------------------------------
        // http.stream(method, url, body[, headers][, timeout]) -> streaming
        // response handle (status/headers live; body via http.body_reader).
        "stream" => {
            check_http(
                checker,
                method,
                args,
                3,
                &[Str, Str, Body, RepeatableHeaders, Int],
                span,
            );
            Ty::Bytes
        }
        // http.request_from(method, url, body_reader[, headers][, timeout]):
        // chunked upload pulled from an io reader handle. -> response handle.
        "request_from" => {
            check_http(
                checker,
                method,
                args,
                3,
                &[Str, Str, Reader, Headers, Int],
                span,
            );
            Ty::Bytes
        }
        // http.body_reader(resp) -> io.Reader over the response body (#1805).
        "body_reader" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::IoHandle(zapc_sema_types::IoHandleKind::Reader)
        }
        // http.read_request_stream(conn) -> request handle (body read on demand).
        "read_request_stream" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::Bytes
        }
        // http.req_body_reader(req) -> io reader handle over the request body.
        "req_body_reader" => {
            check_http(checker, method, args, 1, &[Handle], span);
            Ty::IoHandle(zapc_sema_types::IoHandleKind::Reader)
        }
        // http.close_reader(reader) -> unit: release an abandoned stream backend.
        "close_reader" => {
            check_http(checker, method, args, 1, &[Reader], span);
            Ty::Unit
        }
        // --- internal client-pool primitives (#990, prelude-only) -----------
        // Underscore-prefixed, positional-only, synthesized by the prelude
        // `http.Client`; argument counts only (the prelude supplies the types).
        "_pool_new" => {
            expect_pool_argc(checker, method, args, 1, span);
            Ty::Int64
        }
        // TLS-policy pool constructors (#2002): `_pool_new_insecure(max_idle)`
        // and `_pool_new_tls(max_idle, ctx)`. Prelude-only, positional.
        "_pool_new_insecure" => {
            expect_pool_argc(checker, method, args, 1, span);
            Ty::Int64
        }
        "_pool_new_tls" => {
            expect_pool_argc(checker, method, args, 2, span);
            Ty::Int64
        }
        "_pool_do" => {
            expect_pool_argc(checker, method, args, 9, span);
            Ty::Bytes
        }
        // _pool_do_l: the repeatable-request-headers twin of _pool_do (#2375),
        // headers passed as a list[(str, str)] of pairs. Same 9-argument shape.
        "_pool_do_l" => {
            expect_pool_argc(checker, method, args, 9, span);
            Ty::Bytes
        }
        "_pool_close" => {
            expect_pool_argc(checker, method, args, 1, span);
            Ty::Unit
        }
        // _stream_pool(pool, method, url, body, headers, timeout) -> streaming
        // response handle (#2380): a streaming request over the Client's TLS
        // policy (verify / context). Prelude-only, positional.
        "_stream_pool" => {
            expect_pool_argc(checker, method, args, 6, span);
            Ty::Bytes
        }
        // Per-Client dial config (#2378/#2379): `_pool_set_source(pool, src)`
        // binds a source address before each dial — `src` is the `(str, int64)`
        // tuple passed whole and unpacked in the runtime; `_pool_set_proxy(pool,
        // mode, url)` sets an explicit proxy / force-direct. Prelude-only,
        // positional (the prelude supplies the types).
        "_pool_set_source" => {
            expect_pool_argc(checker, method, args, 2, span);
            Ty::Unit
        }
        "_pool_set_proxy" => {
            expect_pool_argc(checker, method, args, 3, span);
            Ty::Unit
        }
        _ => return None,
    })
}

/// Arity-only check for the internal `_pool_*` seam calls, inferring each
/// argument so sub-expressions are still type-checked.
fn expect_pool_argc(checker: &mut Checker, method: &str, args: &[Arg], n: usize, span: Span) {
    if args.len() != n {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "http.{method}() takes {n} argument(s), found {}",
                args.len()
            ),
            span,
        );
    }
    for a in args {
        checker.infer(&a.value);
    }
}
