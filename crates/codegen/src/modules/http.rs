//! `http` module — runtime-symbol declarations (ticket #104, D-0056).
//!
//! HTTP/1.1 over the `net` sockets. The client (`get`/`post`/`request`, with
//! optional `_h` request-header forms taking a `dict[str,str]` — #280) returns
//! an opaque `ZapHttpResp` handle unpacked by `status`/`body`/`header`; the
//! server (`read_request`) returns an opaque `ZapHttpReq` handle unpacked by
//! `req_method`/`req_path`/`req_version`/`req_header`/`req_headers`/`req_body`, and `respond` writes a reply
//! (with an optional `_h` form taking a `dict[str,str]` of response headers —
//! #279).
//! Handles flow as `ptr`, status as `int64`, URLs/headers/bodies as `str`.
//! See the "net / http (#104)" section of `zaprt.c`.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    // client
    cg.declare_rt("zap_http_get", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_get_h", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_http_post", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_http_post_h",
        &[p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_request",
        &[p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_request_h",
        &[p.into(), p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    // timeout-bearing client forms (#986): a trailing `int64` total-deadline in
    // milliseconds. Headers are always present (the seam binder defaults them to
    // `{}` when a caller supplies only `timeout`), so each `_ht` entry is its
    // `_h` twin plus the trailing `i64`.
    cg.declare_rt(
        "zap_http_get_ht",
        &[p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_post_ht",
        &[p.into(), p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_request_ht",
        &[p.into(), p.into(), p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    // internal client-pool primitives (#990): the keep-alive pool behind the
    // prelude `http.Client`. The pool is a stable non-GC pointer passed as an
    // int64 handle.
    cg.declare_rt("zap_http_pool_new", &[i.into()], Some(i.into()));
    // TLS-policy pool constructors (#2002): `verify=False` (no peer check) and a
    // user `tls` client context (handle passed as a pointer). Both return the
    // int64 pool handle, like `zap_http_pool_new`.
    cg.declare_rt("zap_http_pool_new_insecure", &[i.into()], Some(i.into()));
    cg.declare_rt(
        "zap_http_pool_new_tls",
        &[i.into(), p.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_http_pool_do",
        &[
            i.into(), // pool handle
            p.into(), // method
            p.into(), // url
            p.into(), // body
            p.into(), // headers (dict, may be empty)
            i.into(), // timeout_ms
            i.into(), // follow (0/1)
            i.into(), // max_redirects
            i.into(), // max_response_bytes (0 = unlimited, #1448)
        ],
        Some(p.into()),
    );
    cg.declare_rt("zap_http_pool_close", &[i.into()], None);
    // Repeatable request headers on http.Client (#2375): the _pool_do twin taking
    // `headers` as a list[(str, str)] of pairs (same 9-argument shape).
    cg.declare_rt(
        "zap_http_pool_do_l",
        &[
            i.into(),
            p.into(),
            p.into(),
            p.into(),
            p.into(),
            i.into(),
            i.into(),
            i.into(),
            i.into(),
        ],
        Some(p.into()),
    );
    // Repeatable request headers on the top-level verbs + streaming client
    // (#2375): the `_hl`/`_htl` twins take `headers` as a list[(str, str)] of
    // pairs (order + duplicates preserved on the wire) instead of a dict.
    cg.declare_rt("zap_http_get_hl", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_http_get_htl",
        &[p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_post_hl",
        &[p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_post_htl",
        &[p.into(), p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_request_hl",
        &[p.into(), p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_request_htl",
        &[p.into(), p.into(), p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_stream_hl",
        &[p.into(), p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_stream_htl",
        &[p.into(), p.into(), p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    // Streaming request over an http.Client's TLS policy (#2380): pool handle,
    // method, url, body, headers (dict), timeout -> streaming response handle.
    cg.declare_rt(
        "zap_http_stream_pool",
        &[i.into(), p.into(), p.into(), p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    // Per-Client dial config (#2378/#2379): source address (host str + port) and
    // an explicit proxy override (mode + url str). Prelude-only, positional.
    // #2378: the source-address (str, int64) tuple is passed WHOLE (one pointer)
    // and unpacked in the runtime, avoiding heterogeneous-tuple element access in
    // the prelude (which would mis-lower the int64 field to a pointer).
    cg.declare_rt("zap_http_pool_set_source", &[i.into(), p.into()], None);
    cg.declare_rt(
        "zap_http_pool_set_proxy",
        &[i.into(), i.into(), p.into()],
        None,
    );
    // client response header enumeration (#989): count + positional name/value,
    // the list[(str,str)] assembled in lowering (the `req_headers` pattern).
    cg.declare_rt("zap_http_resp_header_count", &[p.into()], Some(i.into()));
    cg.declare_rt(
        "zap_http_resp_header_name",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_resp_header_val",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    // Set-Cookie parsing (#989): one getter per prelude `Cookie` field, the
    // struct built in lowering (the `url.split` / `UrlParts` pattern). String
    // fields return `str` (ptr); `secure` / `http_only` an int64 0/1 normalized
    // to the struct's bool field in lowering. `max_age` is an int64 parsed value
    // paired with a `_present` 0/1 flag (#1524) — lowering wraps the two into the
    // `Optional[int64] max_age` field (present -> Some, absent/malformed -> None).
    cg.declare_rt("zap_http_cookie_name", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_cookie_value", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_cookie_domain", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_cookie_path", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_cookie_expires", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_cookie_same_site", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_cookie_max_age", &[p.into()], Some(i.into()));
    cg.declare_rt(
        "zap_http_cookie_max_age_present",
        &[p.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_http_cookie_secure", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_http_cookie_http_only", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_http_status", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_http_body", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_header", &[p.into(), p.into()], Some(p.into()));
    // multi-value / Optional header access (#1999). `*_opt` returns a nullable
    // `str` (NULL = absent) wrapped as a niche `Optional[str]` in lowering;
    // `*_all` returns a `list[str]` ZapList.
    cg.declare_rt("zap_http_header_opt", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_http_header_all", &[p.into(), p.into()], Some(p.into()));
    // redirect-following result accessors (#987)
    cg.declare_rt("zap_http_final_url", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_redirects", &[p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_http_url",
        &[p.into(), i.into(), p.into()],
        Some(p.into()),
    );
    // server
    cg.declare_rt("zap_http_read_request", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_req_method", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_req_path", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_req_header", &[p.into(), p.into()], Some(p.into()));
    // server-side multi-value / Optional request header access (#1999).
    cg.declare_rt(
        "zap_http_req_header_opt",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_req_header_all",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    // req_headers enumeration backing (#960): count + positional name/value, the
    // list[(str,str)] itself assembled in lowering.
    cg.declare_rt("zap_http_req_header_count", &[p.into()], Some(i.into()));
    cg.declare_rt(
        "zap_http_req_header_name",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_req_header_val",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_http_req_body", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_req_version", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_respond", &[p.into(), i.into(), p.into()], None);
    cg.declare_rt(
        "zap_http_respond_h",
        &[p.into(), i.into(), p.into(), p.into()],
        None,
    );
    // list-of-pairs response headers (#1998): repeatable headers (multiple
    // Set-Cookie). `pairs` is a ZapList of (str, str) tuples.
    cg.declare_rt(
        "zap_http_respond_hl",
        &[p.into(), i.into(), p.into(), p.into()],
        None,
    );
    // request Cookie-header parsing (#1998): count + positional name/value, the
    // list[(str, str)] assembled in lowering (the parse_set_cookie/req_headers
    // pattern). Peer address (#2003) over either transport.
    cg.declare_rt("zap_http_cookie_pairs_count", &[p.into()], Some(i.into()));
    cg.declare_rt(
        "zap_http_cookie_pairs_name",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_cookie_pairs_val",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_http_peer_address", &[p.into()], Some(p.into()));
    // send_error(conn, status, message) -> unit (#2373): a framed plain-text
    // error reply over the connection. `message` is empty for the 2-arg form.
    cg.declare_rt("zap_http_send_error", &[p.into(), i.into(), p.into()], None);
    // Streaming / incremental server responses (#2374): begin_response (head +
    // framing decision) returns an opaque writer handle (ptr); the `_h`/`_hl`
    // forms take a dict / list-of-pairs of headers. write_chunk streams a piece,
    // end_response finishes, keep_alive(req) -> i64 0/1.
    cg.declare_rt(
        "zap_http_begin_response",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_begin_response_h",
        &[p.into(), i.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_begin_response_hl",
        &[p.into(), i.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_http_write_chunk", &[p.into(), p.into()], None);
    cg.declare_rt("zap_http_end_response", &[p.into()], None);
    cg.declare_rt("zap_http_keep_alive", &[p.into()], Some(i.into()));
    // Set-Cookie builder (#2376): name, value, domain, path, expires (str),
    // max_age (i64, the absent sentinel when omitted), secure, http_only (i64
    // 0/1), same_site (str) -> the formatted Set-Cookie value (str). A pure
    // formatter; raises ValueError on CR/LF/NUL/';' injection.
    cg.declare_rt(
        "zap_http_set_cookie",
        &[
            p.into(), // name
            p.into(), // value
            p.into(), // domain
            p.into(), // path
            p.into(), // expires
            i.into(), // max_age
            i.into(), // secure
            i.into(), // http_only
            p.into(), // same_site
        ],
        Some(p.into()),
    );
    // streaming (#2366): `stream` / `request_from` mirror the `_h`/`_ht` arity
    // forms of `request`; the readers and the server streaming request reader are
    // single-handle. All handles flow as `ptr`.
    cg.declare_rt(
        "zap_http_stream",
        &[p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_stream_h",
        &[p.into(), p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_stream_ht",
        &[p.into(), p.into(), p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_request_from",
        &[p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_request_from_h",
        &[p.into(), p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_http_request_from_ht",
        &[p.into(), p.into(), p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_http_body_reader", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_read_request_stream", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_http_req_body_reader", &[p.into()], Some(p.into()));
}
