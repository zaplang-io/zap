//! `http` module — lowering facet (ticket #104, D-0056).
//!
//! Each call lowers to a backing `zap_http_*` runtime entry point. The network
//! calls (`get`/`post`/`request`/`read_request`/`respond`) may raise (connect
//! failure, malformed message, https-not-supported) so they are emitted with
//! `throwing_call`; the pure accessors on an already-parsed handle are plain
//! infallible calls.

use zapc_syntax::ast;

use super::support::{call_ret, call_void, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "http",
    lower,
};

/// Emit a constant string `Value` (a `ptr`), used to supply the HTTP method for
/// the `put`/`patch`/`delete`/`head`/`options` verbs (which reuse the shared
/// `request` runtime path with a fixed method) and the empty body for a bodiless
/// verb or the 2-argument `request` form (#2002).
fn str_const(lowerer: &mut FnLower, s: &str) -> Value {
    let dest = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest,
        bytes: s.as_bytes().to_vec(),
    });
    dest
}

/// Lower a method verb (`put`/`patch`/`delete`/`head`/`options`) by routing it
/// through the shared `zap_http_request{,_h,_ht}` runtime entry points with a
/// constant method and, for a bodiless verb, a constant empty body. `verb_args`
/// is the lowered argument list the facet received, in declared positional order
/// after the seam reorder. `has_body` is true for `put`/`patch` (the argument at
/// index 1 is the body) and false for the bodiless verbs (an empty body is
/// synthesized before the optional headers / timeout).
fn lower_http_verb(
    lowerer: &mut FnLower,
    method_token: &str,
    has_body: bool,
    verb_args: Vec<Value>,
) -> (Value, Ty) {
    let m = str_const(lowerer, method_token);
    let url = verb_args[0];
    // Assemble the request arguments: method, url, body, then the optional
    // headers / timeout carried in the remaining slots.
    let (body, rest): (Value, &[Value]) = if has_body {
        (verb_args[1], &verb_args[2..])
    } else {
        (str_const(lowerer, ""), &verb_args[1..])
    };
    let mut req = vec![m, url, body];
    req.extend_from_slice(rest);
    match req.len() {
        // method, url, body, headers, timeout
        5 => call_ret(lowerer, "zap_http_request_ht", req, Ty::Bytes, true),
        // method, url, body, headers
        4 => call_ret(lowerer, "zap_http_request_h", req, Ty::Bytes, true),
        // method, url, body
        _ => call_ret(lowerer, "zap_http_request", req, Ty::Bytes, true),
    }
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        // client — the headers-bearing forms (one extra `dict[str,str]` arg,
        // #280) lower to the `_h` runtime entry points, and the timeout-bearing
        // forms (a trailing `int64` ms total deadline, #986) to the `_ht` ones
        // (headers always present — the seam binder fills it with `{}` when only
        // `timeout` is supplied). Sema fixes the arities, so the arg count alone
        // selects the entry point.
        // The response handle is an opaque GC pointer word sema types as `bytes`
        // (`crates/sema/src/modules/http.rs`); the IR must agree (`Ty::Bytes`, not
        // a bare `str` `Ty::Ptr`) so a response stored in a `list[bytes]` /
        // `dict[.., bytes]` is not mis-rejected now that `bytes` and `str` are
        // distinct `Elem` kinds (#1074, D-0241). Same pointer word at codegen.
        "get" if a.len() == 3 => call_ret(lowerer, "zap_http_get_ht", a, Ty::Bytes, true),
        "get" if a.len() == 2 => call_ret(lowerer, "zap_http_get_h", a, Ty::Bytes, true),
        "get" => call_ret(lowerer, "zap_http_get", a, Ty::Bytes, true),
        "post" if a.len() == 4 => call_ret(lowerer, "zap_http_post_ht", a, Ty::Bytes, true),
        "post" if a.len() == 3 => call_ret(lowerer, "zap_http_post_h", a, Ty::Bytes, true),
        "post" => call_ret(lowerer, "zap_http_post", a, Ty::Bytes, true),
        "request" if a.len() == 5 => call_ret(lowerer, "zap_http_request_ht", a, Ty::Bytes, true),
        "request" if a.len() == 4 => call_ret(lowerer, "zap_http_request_h", a, Ty::Bytes, true),
        // Body-optional `request` (#2002): `http.request("DELETE", url)` reaches
        // lowering as two all-positional arguments (the seam binder leaves the
        // trailing body/headers absent). Complete it with a constant empty body
        // so it lowers to the 3-argument `zap_http_request`.
        "request" if a.len() == 2 => {
            let body = str_const(lowerer, "");
            call_ret(
                lowerer,
                "zap_http_request",
                vec![a[0], a[1], body],
                Ty::Bytes,
                true,
            )
        }
        "request" => call_ret(lowerer, "zap_http_request", a, Ty::Bytes, true),
        // Method verbs (#2002) reuse the shared `request` runtime path with a
        // constant method; `put`/`patch` carry a body, the rest are bodiless.
        "put" => lower_http_verb(lowerer, "PUT", true, a),
        "patch" => lower_http_verb(lowerer, "PATCH", true, a),
        "delete" => lower_http_verb(lowerer, "DELETE", false, a),
        "head" => lower_http_verb(lowerer, "HEAD", false, a),
        "options" => lower_http_verb(lowerer, "OPTIONS", false, a),
        "status" => call_ret(lowerer, "zap_http_status", a, Ty::I64, false),
        "body" => call_ret(lowerer, "zap_http_body", a, Ty::Ptr, false),
        // body_bytes(resp) -> bytes (#2001): the same response-body buffer as
        // `body` (str and bytes share the `{len; data[]}` runtime object), typed
        // `bytes` so `len()` is byte-accurate and it flows into `list[bytes]` /
        // `dict[.., bytes]` with the right element kind (#1074).
        "body_bytes" => call_ret(lowerer, "zap_http_body", a, Ty::Bytes, false),
        "header" => call_ret(lowerer, "zap_http_header", a, Ty::Ptr, false),
        // redirect-following accessors (#987): pure reads on the response handle.
        "final_url" => call_ret(lowerer, "zap_http_final_url", a, Ty::Ptr, false),
        "redirects" => call_ret(lowerer, "zap_http_redirects", a, Ty::Ptr, false),
        // Builds a bounded URL buffer; raises a catchable `MemoryError` on
        // allocation failure (#1581), so it needs an unwind edge inside a `try`.
        "url" => call_ret(lowerer, "zap_http_url", a, Ty::Ptr, true),
        // server
        // The request handle, like the response handle, is sema-typed `bytes`.
        "read_request" => call_ret(lowerer, "zap_http_read_request", a, Ty::Bytes, true),
        "method" => call_ret(lowerer, "zap_http_req_method", a, Ty::Ptr, false),
        "path" => call_ret(lowerer, "zap_http_req_path", a, Ty::Ptr, false),
        "req_header" => call_ret(lowerer, "zap_http_req_header", a, Ty::Ptr, false),
        // req_headers(req) -> list[(str, str)]: enumerate the raw header block
        // (#960, D-0197). Assembled in lowering (a counted loop over the three
        // `zap_http_req_header_{count,name,val}` accessors + the compiler's own
        // tuple path) so the `(str, str)` GC layout matches codegen, exactly like
        // `dict[str, str].items()`.
        "req_headers" => lowerer.lower_http_req_headers(a[0]),
        // client response header enumeration (#989): list[(str,str)] assembled in
        // lowering, the `req_headers` twin.
        "headers" => lowerer.lower_http_resp_headers(a[0]),
        // Set-Cookie parsing (#989): build the prelude `Cookie` value struct.
        "parse_set_cookie" => lowerer.lower_http_parse_set_cookie(a[0]),
        "req_body" => call_ret(lowerer, "zap_http_req_body", a, Ty::Ptr, false),
        // req_body_bytes(req) -> bytes (#2001): server twin of body_bytes.
        "req_body_bytes" => call_ret(lowerer, "zap_http_req_body", a, Ty::Bytes, false),
        "req_version" => call_ret(lowerer, "zap_http_req_version", a, Ty::Ptr, false),
        // respond — the headers-bearing form (one extra `dict[str,str]` arg,
        // #279) lowers to the `_h` entry point; sema fixes the arities.
        "respond" if a.len() == 4 => call_void(lowerer, "zap_http_respond_h", a, true),
        "respond" => call_void(lowerer, "zap_http_respond", a, true),
        // streaming (#2366): the `stream` / `request_from` verbs mirror the
        // `_h`/`_ht` arity selection of `request`; the readers and close are
        // single-handle. The response/request/reader handles are sema-typed
        // `bytes` (opaque GC pointer), same as the eager handles.
        "stream" if a.len() == 5 => call_ret(lowerer, "zap_http_stream_ht", a, Ty::Bytes, true),
        "stream" if a.len() == 4 => call_ret(lowerer, "zap_http_stream_h", a, Ty::Bytes, true),
        "stream" => call_ret(lowerer, "zap_http_stream", a, Ty::Bytes, true),
        "request_from" if a.len() == 5 => {
            call_ret(lowerer, "zap_http_request_from_ht", a, Ty::Bytes, true)
        }
        "request_from" if a.len() == 4 => {
            call_ret(lowerer, "zap_http_request_from_h", a, Ty::Bytes, true)
        }
        "request_from" => call_ret(lowerer, "zap_http_request_from", a, Ty::Bytes, true),
        "body_reader" => call_ret(lowerer, "zap_http_body_reader", a, Ty::Bytes, true),
        "read_request_stream" => {
            call_ret(lowerer, "zap_http_read_request_stream", a, Ty::Bytes, true)
        }
        "req_body_reader" => call_ret(lowerer, "zap_http_req_body_reader", a, Ty::Bytes, true),
        "close_reader" => call_void(lowerer, "zap_io_reader_close", a, false),
        // internal client-pool primitives (#990): keep-alive pool behind the
        // prelude `http.Client`. `_pool_new`/`_pool_do` can raise (OOM / network
        // / too-many-redirects), so they use throwing calls; `_pool_close` cannot.
        "_pool_new" => call_ret(lowerer, "zap_http_pool_new", a, Ty::I64, true),
        // TLS-policy pool constructors (#2002). Both can raise (OOM; an
        // uninitialized context), so they use throwing calls.
        "_pool_new_insecure" => call_ret(lowerer, "zap_http_pool_new_insecure", a, Ty::I64, true),
        "_pool_new_tls" => call_ret(lowerer, "zap_http_pool_new_tls", a, Ty::I64, true),
        "_pool_do" => call_ret(lowerer, "zap_http_pool_do", a, Ty::Bytes, true),
        "_pool_close" => call_void(lowerer, "zap_http_pool_close", a, false),
        _ => return Ok(None),
    }))
}
