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
use crate::lower::{err, gen_opt_some, optional_layout, FnLower, LowerError};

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

/// Emit a constant `int64` `Value`, used to pad an omitted trailing optional of
/// `http.set_cookie` (#2376) to the backing runtime's fixed argument shape.
fn i64_const(lowerer: &mut FnLower, val: i64) -> Value {
    let dest = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::IConst { dest, val });
    dest
}

/// Widen an argument `Value` to `int64` for a runtime entry declared with an
/// `i64` parameter — a `bool` (`i1`) flag or an `UntypedInt` literal must be
/// extended, or the emitted call is an invalid LLVM module (zaplang-io/zap#2288).
fn arg_to_i64(lowerer: &mut FnLower, v: Value) -> Value {
    let vt = lowerer.func.value_types[v as usize];
    lowerer.coerce(v, vt, Ty::I64)
}

/// The `http.set_cookie` `max_age` value that means "no Max-Age attribute"
/// (i64::MIN + 1), matching the runtime's `ZAP_HTTP_COOKIE_NO_MAXAGE` sentinel
/// and the seam default lexeme for an omitted `max_age` (#2376).
const COOKIE_NO_MAXAGE: i64 = i64::MIN + 1;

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
        // method, url, body, headers, timeout — the `_htl` twin when `headers` is
        // a list[(str, str)] of repeatable pairs (#2375), else the dict `_ht`.
        5 => {
            let f = if is_list_headers(lowerer, req[3]) {
                "zap_http_request_htl"
            } else {
                "zap_http_request_ht"
            };
            call_ret(lowerer, f, req, Ty::Bytes, true)
        }
        // method, url, body, headers
        4 => {
            let f = if is_list_headers(lowerer, req[3]) {
                "zap_http_request_hl"
            } else {
                "zap_http_request_h"
            };
            call_ret(lowerer, f, req, Ty::Bytes, true)
        }
        // method, url, body
        _ => call_ret(lowerer, "zap_http_request", req, Ty::Bytes, true),
    }
}

/// Is the lowered headers argument a `list[(str, str)]` of pairs (the repeatable
/// request-header form, #2375) rather than a `dict[str, str]`? Selects the `_hl`
/// / `_htl` runtime entry over the `_h` / `_ht` one, as `respond` dispatches.
fn is_list_headers(lowerer: &FnLower, v: Value) -> bool {
    matches!(lowerer.func.value_types[v as usize], Ty::List(_))
}

/// `http.header_opt` / `http.req_header_opt` (#1999): the runtime returns NULL
/// when the header is absent and the joined value (a non-NULL `str`) when
/// present, wrapped here as the niche `Optional[str]` (None <- NULL,
/// Some <- pointer) — the same device as `os.getenv`.
fn lower_http_header_opt(
    lowerer: &mut FnLower,
    func: &str,
    a: Vec<Value>,
) -> Result<(Value, Ty), LowerError> {
    let (value, _) = call_ret(lowerer, func, a, Ty::Ptr, false);
    let sid = *lowerer
        .ctx
        .ids
        .get("Optional$str")
        .ok_or_else(|| err("http.header_opt requires the Optional[str] instance"))?;
    let ty = Ty::Struct(sid);
    let opt = optional_layout(lowerer.ctx, ty)
        .filter(|opt| opt.niche)
        .ok_or_else(|| err("http.header_opt requires the nullable Optional[str] layout"))?;
    Ok((gen_opt_some(lowerer, &opt, value), ty))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let a = lower_args(lowerer, args)?;
    // Optional-returning accessors (#1999) need `?` for the layout lookup, so
    // they are handled before the infallible-arm match.
    match method {
        "header_opt" => {
            return Ok(Some(lower_http_header_opt(
                lowerer,
                "zap_http_header_opt",
                a,
            )?))
        }
        "req_header_opt" => {
            return Ok(Some(lower_http_header_opt(
                lowerer,
                "zap_http_req_header_opt",
                a,
            )?))
        }
        _ => {}
    }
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
        // The headers-bearing client forms dispatch to the repeatable `_hl`/`_htl`
        // entry when the headers argument is a `list[(str, str)]` of pairs (#2375,
        // order + duplicates preserved on the wire), else the dict `_h`/`_ht`. The
        // headers argument is at index 1 (get), 2 (post) or 3 (request).
        "get" if a.len() == 3 => {
            let f = if is_list_headers(lowerer, a[1]) {
                "zap_http_get_htl"
            } else {
                "zap_http_get_ht"
            };
            call_ret(lowerer, f, a, Ty::Bytes, true)
        }
        "get" if a.len() == 2 => {
            let f = if is_list_headers(lowerer, a[1]) {
                "zap_http_get_hl"
            } else {
                "zap_http_get_h"
            };
            call_ret(lowerer, f, a, Ty::Bytes, true)
        }
        "get" => call_ret(lowerer, "zap_http_get", a, Ty::Bytes, true),
        "post" if a.len() == 4 => {
            let f = if is_list_headers(lowerer, a[2]) {
                "zap_http_post_htl"
            } else {
                "zap_http_post_ht"
            };
            call_ret(lowerer, f, a, Ty::Bytes, true)
        }
        "post" if a.len() == 3 => {
            let f = if is_list_headers(lowerer, a[2]) {
                "zap_http_post_hl"
            } else {
                "zap_http_post_h"
            };
            call_ret(lowerer, f, a, Ty::Bytes, true)
        }
        "post" => call_ret(lowerer, "zap_http_post", a, Ty::Bytes, true),
        "request" if a.len() == 5 => {
            let f = if is_list_headers(lowerer, a[3]) {
                "zap_http_request_htl"
            } else {
                "zap_http_request_ht"
            };
            call_ret(lowerer, f, a, Ty::Bytes, true)
        }
        "request" if a.len() == 4 => {
            let f = if is_list_headers(lowerer, a[3]) {
                "zap_http_request_hl"
            } else {
                "zap_http_request_h"
            };
            call_ret(lowerer, f, a, Ty::Bytes, true)
        }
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
        // header_all(resp, name) -> list[str] (#1999): the runtime builds the
        // ZapList of values; typed list[str] (Elem::Ptr) so it iterates like any
        // runtime-built str list (the `net.lookup_host` shape).
        "header_all" => call_ret(
            lowerer,
            "zap_http_header_all",
            a,
            Ty::List(Elem::Ptr),
            false,
        ),
        // redirect-following accessors (#987): pure reads on the response handle.
        "final_url" => call_ret(lowerer, "zap_http_final_url", a, Ty::Ptr, false),
        // redirects(resp) -> list[str] (#2638): the runtime ZapList of hop URLs.
        "redirects" => call_ret(lowerer, "zap_http_redirects", a, Ty::List(Elem::Ptr), false),
        // Builds a bounded URL buffer; raises a catchable `MemoryError` on
        // allocation failure (#1581), so it needs an unwind edge inside a `try`.
        "url" => call_ret(lowerer, "zap_http_url", a, Ty::Ptr, true),
        // server
        // The request handle, like the response handle, is sema-typed `bytes`.
        "read_request" => call_ret(lowerer, "zap_http_read_request", a, Ty::Bytes, true),
        "method" => call_ret(lowerer, "zap_http_req_method", a, Ty::Ptr, false),
        "path" => call_ret(lowerer, "zap_http_req_path", a, Ty::Ptr, false),
        "req_header" => call_ret(lowerer, "zap_http_req_header", a, Ty::Ptr, false),
        // req_header_all(req, name) -> list[str] (#1999), server twin of header_all.
        "req_header_all" => call_ret(
            lowerer,
            "zap_http_req_header_all",
            a,
            Ty::List(Elem::Ptr),
            false,
        ),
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
        // respond — the headers-bearing form (#279/#1998) lowers to the dict
        // entry `_h` or, when the headers argument is a `list[(str, str)]` of
        // pairs, the repeatable `_hl` entry; sema fixes the arities and admits
        // both header shapes. Dispatch on the argument's static type.
        "respond" if a.len() == 4 => {
            if matches!(lowerer.func.value_types[a[3] as usize], Ty::List(_)) {
                call_void(lowerer, "zap_http_respond_hl", a, true)
            } else {
                call_void(lowerer, "zap_http_respond_h", a, true)
            }
        }
        "respond" => call_void(lowerer, "zap_http_respond", a, true),
        // parse_cookie(value) -> list[(str, str)] (#1998): assembled in lowering
        // from the re-parsing count/name/val accessors (the req_headers pattern).
        "parse_cookie" => lowerer.lower_http_header_pairs(
            a[0],
            "zap_http_cookie_pairs_count",
            "zap_http_cookie_pairs_name",
            "zap_http_cookie_pairs_val",
        ),
        // Streaming / incremental server responses (#2374). begin_response writes
        // the head and returns the opaque writer handle (sema-typed bytes); the
        // 3-argument form dispatches on the headers argument's static type (a
        // list[(str, str)] of pairs -> the repeatable `_hl` entry, else the dict
        // `_h`), exactly like respond. All can raise on a transport fault.
        "begin_response" if a.len() == 3 => {
            if matches!(lowerer.func.value_types[a[2] as usize], Ty::List(_)) {
                call_ret(lowerer, "zap_http_begin_response_hl", a, Ty::Bytes, true)
            } else {
                call_ret(lowerer, "zap_http_begin_response_h", a, Ty::Bytes, true)
            }
        }
        "begin_response" => call_ret(lowerer, "zap_http_begin_response", a, Ty::Bytes, true),
        // write_chunk / end_response stream and finish the body; both raise on a
        // transport fault (or a write after end), so they use throwing calls.
        "write_chunk" => call_void(lowerer, "zap_http_write_chunk", a, true),
        "end_response" => call_void(lowerer, "zap_http_end_response", a, true),
        // keep_alive(req) -> bool (#2374): the runtime returns an i64 0/1 (a pure
        // read on the parsed request), narrowed to the `bool` sema promises.
        "keep_alive" => {
            let (v, _) = call_ret(lowerer, "zap_http_keep_alive", a, Ty::I64, false);
            let b = lowerer.coerce(v, Ty::I64, Ty::I1);
            (b, Ty::I1)
        }
        // send_error(conn, status[, message]) -> unit (#2373): write a framed
        // plain-text error reply. The runtime always takes a message string, so
        // the 2-argument form (no message) supplies an empty one here (the
        // body-optional `request` pattern). May raise on a transport fault.
        "send_error" if a.len() == 3 => call_void(lowerer, "zap_http_send_error", a, true),
        "send_error" => {
            let msg = str_const(lowerer, "");
            call_void(lowerer, "zap_http_send_error", vec![a[0], a[1], msg], true)
        }
        // set_cookie(name, value, domain, path, expires, max_age, secure,
        // http_only, same_site) -> str (#2376): a pure formatter, but it raises a
        // catchable ValueError on CR/LF/NUL/';' injection, so it needs an unwind
        // edge. The seam fills interior holes with defaults but leaves trailing
        // optionals absent, so pad to the backing runtime's fixed 9-argument shape
        // here: an absent string attribute is "", an absent `max_age` the absent
        // sentinel, an absent flag 0. `max_age` / the flags widen to i64 (#2288).
        "set_cookie" => {
            let n = a.len();
            let name = a[0];
            let value = a[1];
            let domain = if n > 2 { a[2] } else { str_const(lowerer, "") };
            let path = if n > 3 { a[3] } else { str_const(lowerer, "") };
            let expires = if n > 4 { a[4] } else { str_const(lowerer, "") };
            let max_age = if n > 5 {
                arg_to_i64(lowerer, a[5])
            } else {
                i64_const(lowerer, COOKIE_NO_MAXAGE)
            };
            let secure = if n > 6 {
                arg_to_i64(lowerer, a[6])
            } else {
                i64_const(lowerer, 0)
            };
            let http_only = if n > 7 {
                arg_to_i64(lowerer, a[7])
            } else {
                i64_const(lowerer, 0)
            };
            let same_site = if n > 8 { a[8] } else { str_const(lowerer, "") };
            call_ret(
                lowerer,
                "zap_http_set_cookie",
                vec![
                    name, value, domain, path, expires, max_age, secure, http_only, same_site,
                ],
                Ty::Ptr,
                true,
            )
        }
        // peer_address(conn) -> str (#2003): getpeername; may raise (no peer).
        "peer_address" => call_ret(lowerer, "zap_http_peer_address", a, Ty::Ptr, true),
        // streaming (#2366): the `stream` / `request_from` verbs mirror the
        // `_h`/`_ht` arity selection of `request`; the readers and close are
        // single-handle. The response/request/reader handles are sema-typed
        // `bytes` (opaque GC pointer), same as the eager handles.
        "stream" if a.len() == 5 => {
            let f = if is_list_headers(lowerer, a[3]) {
                "zap_http_stream_htl"
            } else {
                "zap_http_stream_ht"
            };
            call_ret(lowerer, f, a, Ty::Bytes, true)
        }
        "stream" if a.len() == 4 => {
            let f = if is_list_headers(lowerer, a[3]) {
                "zap_http_stream_hl"
            } else {
                "zap_http_stream_h"
            };
            call_ret(lowerer, f, a, Ty::Bytes, true)
        }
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
        "_pool_do_l" => call_ret(lowerer, "zap_http_pool_do_l", a, Ty::Bytes, true),
        "_stream_pool" => call_ret(lowerer, "zap_http_stream_pool", a, Ty::Bytes, true),
        "_pool_close" => call_void(lowerer, "zap_http_pool_close", a, false),
        // Per-Client dial config (#2378/#2379). `_pool_set_source` can raise on
        // OOM; `_pool_set_proxy` can raise ValueError on a malformed proxy URL —
        // both use throwing calls.
        "_pool_set_source" => call_void(lowerer, "zap_http_pool_set_source", a, true),
        "_pool_set_proxy" => call_void(lowerer, "zap_http_pool_set_proxy", a, true),
        _ => return Ok(None),
    }))
}
