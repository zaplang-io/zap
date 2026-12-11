//! `url` module — runtime-symbol declarations (ticket #335, D-0056; parse/build
//! #970, D-0209).
//!
//! The `encoding/url` percent codec lives in the url section of `zaprt.c`. Every
//! entry point takes and returns pointers: the codec functions take a `str` and
//! return a `str`; the query builders take a `dict[str,str]` and return a `str`.
//!
//! The parse/build half (#970) adds: the eight `UrlParts` field getters that
//! `url.split` composes (each `str -> str`, except `has_authority`/`port` which
//! return an `int64`), the `url.build` reassembler (eight component args ->
//! `str`), the query-string readers (`str -> dict`), the repeated-key encoder
//! (`dict[str,list[str]] -> str`) and the RFC-3986 reference resolver
//! `url.join` (`(str, str) -> str`).

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let p = cg.ctx.ptr_type(AddressSpace::default());
    let i64t = cg.ctx.i64_type();
    // Byte-level percent codec: str -> str.
    cg.declare_rt("zap_url_quote", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_quote_path", &[p.into()], Some(p.into()));
    // `safe`-aware encoders (#1964): (s, safe) -> str. `quote_safe` is strict
    // (space -> `%20`), `quote_plus` is the form variant (space -> `+`).
    cg.declare_rt("zap_url_quote_safe", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_url_quote_plus", &[p.into(), p.into()], Some(p.into()));
    // Raw-octet decode to `bytes` (#1964): str -> bytes (same ZapStr carrier).
    cg.declare_rt("zap_url_unquote_to_bytes", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_unquote", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_unquote_plus", &[p.into()], Some(p.into()));
    // `errors=`-aware variants (#1242): (str, errors) -> str. Both may raise (a
    // strict decode on invalid UTF-8, or an unknown `errors` name).
    cg.declare_rt("zap_url_unquote_e", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_url_unquote_plus_e",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    // Query builders: dict[str,str] -> str.
    cg.declare_rt("zap_url_encode_query", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_canonical_query", &[p.into()], Some(p.into()));
    // encode_query options (#1965): (dict, plus, safe) -> str and the ordered
    // (keys, vals, plus, safe) -> str pairs form (the lowering has split the
    // list[(str,str)] into two parallel str lists).
    cg.declare_rt(
        "zap_url_encode_query_opt",
        &[p.into(), i64t.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_url_encode_pairs",
        &[p.into(), p.into(), i64t.into(), p.into()],
        Some(p.into()),
    );

    // Authority-structure validator (url.split / url.join, #1962): str -> void;
    // raises a catchable ValueError on a malformed bracketed host.
    cg.declare_rt("zap_url_check", &[p.into()], None);
    // `UrlParts` field getters (url.split): str -> str, except the two scalar
    // fields which return int64 (has_authority: 0/1; port: value or -1).
    cg.declare_rt("zap_url_scheme", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_has_authority", &[p.into()], Some(i64t.into()));
    cg.declare_rt("zap_url_userinfo", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_host", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_port", &[p.into()], Some(i64t.into()));
    cg.declare_rt("zap_url_path", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_query", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_fragment", &[p.into()], Some(p.into()));
    // netloc field getter (#1967): raw authority slice, str -> str.
    cg.declare_rt("zap_url_netloc", &[p.into()], Some(p.into()));
    // Option-aware split getters (#1967/#1968): each re-parses with allow_frag;
    // scheme_opt also takes the scheme default. port_opt / check_opt may raise.
    cg.declare_rt(
        "zap_url_scheme_opt",
        &[p.into(), p.into(), i64t.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_url_has_authority_opt",
        &[p.into(), i64t.into()],
        Some(i64t.into()),
    );
    cg.declare_rt(
        "zap_url_userinfo_opt",
        &[p.into(), i64t.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_url_host_opt", &[p.into(), i64t.into()], Some(p.into()));
    cg.declare_rt(
        "zap_url_port_opt",
        &[p.into(), i64t.into()],
        Some(i64t.into()),
    );
    cg.declare_rt("zap_url_path_opt", &[p.into(), i64t.into()], Some(p.into()));
    cg.declare_rt(
        "zap_url_query_opt",
        &[p.into(), i64t.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_url_fragment_opt",
        &[p.into(), i64t.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_url_netloc_opt",
        &[p.into(), i64t.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_url_check_opt", &[p.into(), i64t.into()], None);
    // WHATWG accessor helpers (#1967): hostname / username / password backing.
    cg.declare_rt("zap_url_lower", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_ui_has", &[p.into()], Some(i64t.into()));
    cg.declare_rt("zap_url_ui_user", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_ui_has_pass", &[p.into()], Some(i64t.into()));
    cg.declare_rt("zap_url_ui_pass", &[p.into()], Some(p.into()));
    // url.build: (scheme, has_authority, userinfo, host, port, path, query,
    // fragment) -> str.
    cg.declare_rt(
        "zap_url_build",
        &[
            p.into(),
            i64t.into(),
            p.into(),
            p.into(),
            i64t.into(),
            p.into(),
            p.into(),
            p.into(),
        ],
        Some(p.into()),
    );
    // Query readers: str -> dict (parse_query: dict[str,list[str]];
    // parse_query_first: dict[str,str]).
    cg.declare_rt("zap_url_parse_query", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_parse_query_first", &[p.into()], Some(p.into()));
    // Query readers with options (#1966): (q, keep_blank, strict, max_fields,
    // separator, errors[, multi]) -> list[keys,vals] (parse_qsl) / dict
    // (parse_query[_first]). All may raise (strict / max / empty separator /
    // unknown errors).
    cg.declare_rt(
        "zap_url_parse_pairs",
        &[
            p.into(),
            i64t.into(),
            i64t.into(),
            i64t.into(),
            p.into(),
            p.into(),
        ],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_url_parse_query_e",
        &[
            p.into(),
            i64t.into(),
            i64t.into(),
            i64t.into(),
            p.into(),
            p.into(),
            i64t.into(),
        ],
        Some(p.into()),
    );
    // Repeated-key encoder: dict[str,list[str]] -> str.
    cg.declare_rt("zap_url_encode_query_multi", &[p.into()], Some(p.into()));
    // Reference resolver: (base, ref) -> str, and the allow_fragments-aware
    // form (base, ref, allow_frag) -> str (#1968).
    cg.declare_rt("zap_url_join", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_url_join_ex",
        &[p.into(), p.into(), i64t.into()],
        Some(p.into()),
    );
    // defrag / parse / unparse backing (#1968): defrag_url (str -> str), the
    // ParseResult path/params getters (str, allow_frag -> str), and the unparse
    // path reassembler (path, params -> str).
    cg.declare_rt("zap_url_defrag_url", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_url_pr_path", &[p.into(), i64t.into()], Some(p.into()));
    cg.declare_rt(
        "zap_url_pr_params",
        &[p.into(), i64t.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_url_join_params", &[p.into(), p.into()], Some(p.into()));
}
