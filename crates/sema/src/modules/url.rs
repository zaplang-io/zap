//! `url` module — sema facet (ticket #335, D-0056).
//!
//! `encoding/url`: RFC-3986 percent-encoding and decoding over raw UTF-8 bytes,
//! plus the AWS-query canonicalization variant used by SigV4. A `str`'s bytes
//! are its UTF-8 encoding, so encoding proceeds byte-by-byte and is
//! automatically multibyte-correct. The surface:
//!
//! - `url.quote(s) -> str` — strict RFC-3986: unreserved (`A-Za-z0-9-._~`) pass
//!   through, every other byte (incl. `/` and space, which becomes `%20`) is
//!   `%XX` with UPPERCASE hex. This is exactly SigV4's URI-encode, so it is the
//!   primitive the signer calls for query keys/values and single path segments.
//! - `url.quote_path(s) -> str` — like `quote` but leaves `/` unescaped (for an
//!   already-structured path). SigV4 CanonicalURI single-encode; the non-S3
//!   services double-encode, i.e. `url.quote_path(url.quote_path(path))`.
//! - `url.unquote(s[, errors]) -> str` — inverse of `quote`: decode `%XX` (hex
//!   case-insensitive); a `+` stays literal; a malformed/truncated `%` escape
//!   passes through unchanged. The optional `errors` str ("strict" | "replace",
//!   default "replace", #1242) controls UTF-8 handling of the decoded octets:
//!   "replace" (the default, Python `unquote` parity) substitutes U+FFFD for
//!   each maximal invalid subpart; "strict" raises a catchable error on invalid
//!   UTF-8 (like `str(bytes)`).
//! - `url.unquote_plus(s[, errors]) -> str` — like `unquote` but also `+` ->
//!   space, for `application/x-www-form-urlencoded` query values.
//! - `url.encode_query(d: dict[str,str]) -> str` — build `k=v&...` with every
//!   key and value `quote`-encoded, in the dict's iteration order (unspecified,
//!   i.e. hash order; use `canonical_query` when a deterministic order matters).
//! - `url.canonical_query(d: dict[str,str]) -> str` — the SigV4
//!   CanonicalQueryString: every key/value `quote`-encoded, pairs sorted by
//!   encoded key then encoded value, joined with `&`.
//!
//! The parse/build half (#970, D-0209) takes a URL apart and reassembles it:
//!
//! - `url.split(s) -> UrlParts` — RFC-3986 decomposition into the prelude value
//!   struct `UrlParts` (`scheme`, `has_authority`, `userinfo`, `host`, `port`,
//!   `path`, `query`, `fragment`). Like Python `urlsplit` it strips leading
//!   C0-control/space and removes embedded tab/CR/LF (#1962), then raises a
//!   catchable `ValueError` for a malformed bracketed host or a present but
//!   non-numeric / out-of-range `port`. The IPv6 `host` is stored WITHOUT its
//!   brackets (Python `.hostname` form), and `port` is `-1` when absent.
//! - `url.build(parts: UrlParts) -> str` — the inverse of `split` (Python
//!   `urlunsplit`); round-trips a normalized URL (`build(split(s)) == s`). A
//!   host containing `:` (an IPv6 literal) is re-wrapped in `[...]`. Emits the
//!   authority whenever `has_authority` is set or any of userinfo/host/port is
//!   present, and raises a catchable `ValueError` for a port outside `-1` or
//!   `0`-`65535` (#1959/#1960).
//! - `url.parse_query(q: str) -> dict[str, list[str]]` — read `k=v&k=v` into a
//!   multimap (Python `parse_qs`), honoring `%XX`, `+`->space and repeated keys;
//!   a blank value / a key with no `=` is kept with an empty value (Go
//!   `url.ParseQuery` form). A malformed `%XX` escape is left literal, and the
//!   decoded octets are interpreted as UTF-8 with U+FFFD substituted for any
//!   invalid sequence (CPython `parse_qs` default `errors="replace"`, #1963).
//! - `url.parse_query_first(q: str) -> dict[str, str]` — the first value per key
//!   (a scalar convenience over `parse_query`).
//! - `url.join(base: str, ref: str) -> str` — resolve a relative reference
//!   against a base, matching CPython `urljoin` (#1961): segment-based path
//!   resolution (a relative base stays relative, excess `..` is dropped without
//!   anchoring to root), with the reference's / inherited authority passed
//!   through verbatim. Raises `ValueError` for a malformed bracketed host.
//! - `url.encode_query_multi(d: dict[str, list[str]]) -> str` — the repeated-key
//!   query encoder (companion to `encode_query`, which is `dict[str,str]`).
//!
//! `import url` is accepted but not required.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, expect_argc_range, ModuleCheck};
use crate::{assignable, expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "url", check };

/// Require exactly one `str` argument, inferring it either way so the argument
/// expression is still type-checked on an arity mismatch.
fn expect_str(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    expect_argc(checker, "url", method, args, 1, span);
    if let Some(arg) = args.first() {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Str) && !assignable(&t, &Ty::Bytes) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.{method}() expects a str argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
}

/// Type-check `url.unquote` / `url.unquote_plus` (#1242): a required `str`/`bytes`
/// first argument and an optional `errors` `str` (the seam binder has already
/// reordered any keyword and stripped its name, so a supplied `errors` lands in
/// `args[1]`). Each argument is inferred either way so it is still checked on an
/// arity mismatch.
fn expect_unquote(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    expect_argc_range(checker, "url", method, args, 1, 2, span);
    if let Some(arg) = args.first() {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Str) && !assignable(&t, &Ty::Bytes) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.{method}() expects a str argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
    if let Some(arg) = args.get(1) {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Str) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.{method}() expects a str `errors` argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
}

/// Type-check `url.quote` / `url.quote_plus` (#1964): a required `str`/`bytes`
/// first argument and an optional `safe` `str` (the set of extra characters to
/// leave unescaped). Each argument is inferred either way so it is still checked
/// on an arity mismatch.
fn expect_quote(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    expect_argc_range(checker, "url", method, args, 1, 2, span);
    if let Some(arg) = args.first() {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Str) && !assignable(&t, &Ty::Bytes) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.{method}() expects a str argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
    if let Some(arg) = args.get(1) {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Str) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.{method}() expects a str `safe` argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
}

/// Require exactly one argument assignable to `want` (a query map), with a
/// human-readable `desc` for the diagnostic.
fn expect_dict(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    span: Span,
    want: Ty,
    desc: &str,
) {
    expect_argc(checker, "url", method, args, 1, span);
    if let Some(arg) = args.first() {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &want) {
            checker.error(
                ErrorCode::ZAP4024,
                format!("url.{method}() expects {desc}, found {}", t.display()),
                expr_span(&arg.value),
            );
        }
    }
}

/// Type-check `url.encode_query` (#1965): `(query[, plus: bool][, safe: str])`.
/// `query` is either a `dict[str, str]` (hash order) or an ordered
/// `list[(str, str)]` (caller order, interleaved repeats preserved). `plus`
/// selects the `application/x-www-form-urlencoded` form (space -> `+`); `safe`
/// is the extra pass-through set. Both options are keyword-capable.
fn expect_encode_query(checker: &mut Checker, args: &[Arg], span: Span) {
    expect_argc_range(checker, "url", "encode_query", args, 1, 3, span);
    let dict_ty = Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Str));
    let list_ty = Ty::List(Box::new(Ty::Tuple(vec![Ty::Str, Ty::Str])));
    if let Some(arg) = args.first() {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &dict_ty) && !assignable(&t, &list_ty) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.encode_query() expects a dict[str, str] or list[(str, str)] \
                     argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
    if let Some(arg) = args.get(1) {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Bool) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.encode_query() expects a bool `plus` argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
    if let Some(arg) = args.get(2) {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Str) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.encode_query() expects a str `safe` argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
}

/// Type-check the shared query-reader options (#1966) on `url.parse_qsl` /
/// `url.parse_query` / `url.parse_query_first`: a required `str`/`bytes` query,
/// then `keep_blank_values: bool`, `strict_parsing: bool`, `max_num_fields:
/// int64`, `separator: str`, `errors: str`, all optional and keyword-capable.
/// Each argument is inferred either way so it is still checked on an arity
/// mismatch.
fn expect_parse_query(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    expect_argc_range(checker, "url", method, args, 1, 6, span);
    if let Some(arg) = args.first() {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Str) && !assignable(&t, &Ty::Bytes) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.{method}() expects a str argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
    // (name, position, expected type, human description).
    let opts: [(&str, usize, &Ty, &str); 5] = [
        ("keep_blank_values", 1, &Ty::Bool, "a bool"),
        ("strict_parsing", 2, &Ty::Bool, "a bool"),
        ("max_num_fields", 3, &Ty::Int64, "an int64"),
        ("separator", 4, &Ty::Str, "a str"),
        ("errors", 5, &Ty::Str, "a str"),
    ];
    for (name, pos, want, desc) in opts {
        if let Some(arg) = args.get(pos) {
            let t = checker.infer(&arg.value);
            if !assignable(&t, want) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "url.{method}() expects {desc} `{name}` argument, found {}",
                        t.display()
                    ),
                    expr_span(&arg.value),
                );
            }
        }
    }
}

/// Type-check `url.split` / `url.parse` (#1967/#1968): a required `str`/`bytes`
/// URL, then an optional `scheme: str` default and `allow_fragments: bool`, both
/// keyword-capable. Each argument is inferred either way.
fn expect_split(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    expect_argc_range(checker, "url", method, args, 1, 3, span);
    if let Some(arg) = args.first() {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Str) && !assignable(&t, &Ty::Bytes) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.{method}() expects a str argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
    if let Some(arg) = args.get(1) {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Str) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.{method}() expects a str `scheme` argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
    if let Some(arg) = args.get(2) {
        let t = checker.infer(&arg.value);
        if !assignable(&t, &Ty::Bool) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "url.{method}() expects a bool `allow_fragments` argument, found {}",
                    t.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
}

/// The prelude value-struct name `url.split` returns / `url.build` consumes.
/// Kept in step with `zapc_syntax::parser::PRELUDE_SRC`.
const URL_PARTS: &str = "UrlParts";

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The underscore-prefixed entry points are the `_lower` / `_ui_*` helpers behind the prelude `ParseResult` accessors (#2483). Outside a
    // compiler-internal (prelude-origin) body fall through to `None`, so the
    // registry reports "module 'url' has no function '…'".
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    Some(match method {
        // Byte-level percent encoder keeping `/`: str -> str.
        "quote_path" => {
            expect_str(checker, method, args, span);
            Ty::Str
        }
        // Percent encoders with an optional `safe` set (#1964): `quote` is the
        // strict RFC-3986 form (space -> `%20`); `quote_plus` is the
        // form-encoded variant (space -> `+`). Both: `(s[, safe]) -> str`.
        "quote" | "quote_plus" => {
            expect_quote(checker, method, args, span);
            Ty::Str
        }
        // Percent-decode `%XX` to raw octets, returned as `bytes` with no UTF-8
        // interpretation and no `+` mapping (Python `unquote_to_bytes`, #1964).
        "unquote_to_bytes" => {
            expect_str(checker, method, args, span);
            Ty::Bytes
        }
        // Percent decoders: `(s: str[, errors: str]) -> str` (#1242). `errors`
        // ("strict" | "replace") selects how invalid UTF-8 in the decoded octets
        // is handled; it is optional and defaults to strict. The value set is not
        // statically constrained (an unknown name raises at runtime, like
        // CPython's codec lookup), so `errors` only needs to be a `str`.
        "unquote" | "unquote_plus" => {
            expect_unquote(checker, method, args, span);
            Ty::Str
        }
        // SigV4 canonical query builder over a dict[str,str] (sorted).
        "canonical_query" => {
            expect_dict(
                checker,
                method,
                args,
                span,
                Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Str)),
                "a dict[str, str] argument",
            );
            Ty::Str
        }
        // Query builder (#1965): dict[str,str] OR ordered list[(str,str)], with
        // optional `plus` (form mode) and `safe` set.
        "encode_query" => {
            expect_encode_query(checker, args, span);
            Ty::Str
        }
        // Repeated-key query encoder over a dict[str, list[str]] (#970).
        "encode_query_multi" => {
            expect_dict(
                checker,
                method,
                args,
                span,
                Ty::Dict(Box::new(Ty::Str), Box::new(Ty::List(Box::new(Ty::Str)))),
                "a dict[str, list[str]] argument",
            );
            Ty::Str
        }
        // Decompose a URL into the prelude `UrlParts` value struct (#970, with
        // `scheme=` default + `allow_fragments=` #1967/#1968).
        "split" => {
            expect_split(checker, method, args, span);
            Ty::Named(URL_PARTS.to_string(), vec![])
        }
        // WHATWG accessor helpers backing `UrlParts.hostname()` / `username()` /
        // `password()` (#1967): single-`str` private primitives. `_lower`,
        // `_ui_user`, `_ui_pass` return a `str`; `_ui_has`, `_ui_has_pass` return
        // an `int64` flag the prelude method compares against 0.
        "_lower" | "_ui_user" | "_ui_pass" => {
            expect_str(checker, method, args, span);
            Ty::Str
        }
        "_ui_has" | "_ui_has_pass" => {
            expect_str(checker, method, args, span);
            Ty::Int64
        }
        // Reassemble a URL from a `UrlParts` value struct (#970).
        "build" => {
            expect_argc(checker, "url", method, args, 1, span);
            if let Some(arg) = args.first() {
                let t = checker.infer(&arg.value);
                if !assignable(&t, &Ty::Named(URL_PARTS.to_string(), vec![]))
                    && !matches!(t, Ty::Unknown)
                {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "url.{method}() expects a UrlParts argument, found {}",
                            t.display()
                        ),
                        expr_span(&arg.value),
                    );
                }
            }
            Ty::Str
        }
        // Query-string readers (#970, options #1966): str -> dict.
        "parse_query" => {
            expect_parse_query(checker, method, args, span);
            Ty::Dict(Box::new(Ty::Str), Box::new(Ty::List(Box::new(Ty::Str))))
        }
        "parse_query_first" => {
            expect_parse_query(checker, method, args, span);
            Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Str))
        }
        // Ordered query reader (#1966): str -> list[(str, str)], preserving
        // caller order and interleaved repeated keys (Python `parse_qsl`).
        "parse_qsl" => {
            expect_parse_query(checker, method, args, span);
            Ty::List(Box::new(Ty::Tuple(vec![Ty::Str, Ty::Str])))
        }
        // RFC-3986 reference resolution (#970): (base, ref[, allow_fragments])
        // -> str (allow_fragments #1968).
        "join" => {
            expect_argc_range(checker, "url", method, args, 2, 3, span);
            for arg in args.iter().take(2) {
                let t = checker.infer(&arg.value);
                if !assignable(&t, &Ty::Str) && !assignable(&t, &Ty::Bytes) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "url.{method}() expects str arguments, found {}",
                            t.display()
                        ),
                        expr_span(&arg.value),
                    );
                }
            }
            if let Some(arg) = args.get(2) {
                let t = checker.infer(&arg.value);
                if !assignable(&t, &Ty::Bool) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "url.{method}() expects a bool `allow_fragments` argument, found {}",
                            t.display()
                        ),
                        expr_span(&arg.value),
                    );
                }
            }
            Ty::Str
        }
        // urldefrag (#1968): str -> the Defrag value struct (url, fragment).
        "defrag" => {
            expect_str(checker, method, args, span);
            Ty::Named("Defrag".to_string(), vec![])
        }
        // urlparse (#1968): like split but into ParseResult (adds legacy params).
        "parse" => {
            expect_split(checker, method, args, span);
            Ty::Named("ParseResult".to_string(), vec![])
        }
        // urlunparse (#1968): ParseResult -> str.
        "unparse" => {
            expect_argc(checker, "url", method, args, 1, span);
            if let Some(arg) = args.first() {
                let t = checker.infer(&arg.value);
                if !assignable(&t, &Ty::Named("ParseResult".to_string(), vec![]))
                    && !matches!(t, Ty::Unknown)
                {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "url.{method}() expects a ParseResult argument, found {}",
                            t.display()
                        ),
                        expr_span(&arg.value),
                    );
                }
            }
            Ty::Str
        }
        _ => return None,
    })
}
