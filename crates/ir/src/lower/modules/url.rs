//! `url` module — lowering facet (ticket #335, D-0056; parse/build #970,
//! D-0209).
//!
//! The percent codec and the `dict[str,str]` query builders each lower to a
//! backing `zap_url_*` C entry point in `zaprt.c`: `str`/`dict` values are
//! pointers and the result is a `str` (pointer); none of them raise.
//!
//! The parse/build half (#970):
//!
//!   * `split(s)` builds the prelude `UrlParts` value struct — `StructNew` then
//!     a `FieldSet` per component, each fed by a `zap_url_<field>(s)` runtime
//!     getter (the `KeyInfo` pattern, crypto #643). `has_authority` is a C
//!     `int64` 0/1 normalized to an `i1`; `port` is an `int64` (`-1` absent) and
//!     is the one throwing getter — a present but invalid port raises a
//!     catchable `ValueError`.
//!   * `build(parts)` reads the eight fields back with `FieldGet` and hands them
//!     to a single `zap_url_build` call (the `i1` `has_authority` widened to the
//!     `int64` the runtime takes).
//!   * `parse_query` / `parse_query_first` lower a `str` to a freshly-built dict;
//!     `encode_query_multi` a `dict[str,list[str]]` to a `str`; `join` resolves
//!     `(base, ref)` to a `str`. All are plain (infallible) pointer calls.

use zapc_syntax::ast;

use super::support::{call_bool, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{elem_kind, err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "url", lower };

/// The prelude `UrlParts` field getters, in field order. `has_authority` and
/// `port` return an `int64`; the rest return a `str` (pointer).
const SCHEME: &str = "zap_url_scheme";
const USERINFO: &str = "zap_url_userinfo";
const HOST: &str = "zap_url_host";
const PATH: &str = "zap_url_path";
const QUERY: &str = "zap_url_query";
const FRAGMENT: &str = "zap_url_fragment";

/// Resolve the prelude `UrlParts` struct id (injected by the parser's prelude
/// whenever the `url` surface is used).
fn url_parts_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("UrlParts")
        .copied()
        .ok_or_else(|| err("UrlParts struct unavailable (built-in prelude missing)"))
}

/// Emit a constant `str` `Value` (an omitted optional `safe` set pads the
/// runtime's fixed `(s, safe)` shape with an empty string).
fn str_const(lowerer: &mut FnLower, s: &str) -> Value {
    let dest = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest,
        bytes: s.as_bytes().to_vec(),
    });
    dest
}

/// `url.quote(s[, safe])` / `url.quote_plus(s[, safe])` (#1964). `quote` with no
/// `safe` is the existing strict encoder (`zap_url_quote`); with `safe` it keeps
/// those extra bytes (`zap_url_quote_safe`). `quote_plus` always takes a `safe`
/// (padded to "" when omitted) and maps space -> `+`. All are infallible plain
/// calls returning a `str`.
fn lower_quote(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    plus: bool,
) -> Result<(Value, Ty), LowerError> {
    let (s, _) = lowerer.expr(&args[0].value)?;
    let d = lowerer.new_value(Ty::Ptr);
    if plus {
        let safe = match args.get(1) {
            Some(a) => lowerer.expr(&a.value)?.0,
            None => str_const(lowerer, ""),
        };
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: "zap_url_quote_plus".to_string(),
            args: vec![s, safe],
        });
    } else if let Some(a) = args.get(1) {
        let safe = lowerer.expr(&a.value)?.0;
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: "zap_url_quote_safe".to_string(),
            args: vec![s, safe],
        });
    } else {
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: "zap_url_quote".to_string(),
            args: vec![s],
        });
    }
    Ok((d, Ty::Ptr))
}

/// Widen a `bool` (`i1`) argument `Value` to the `int64` the runtime flag
/// parameters are declared with (a hand-lowered call passing an `i1` to an
/// `i64`-declared entry is an invalid LLVM module, zaplang-io/zap#2288).
fn arg_to_i64(lowerer: &mut FnLower, v: Value) -> Value {
    let vt = lowerer.func.value_types[v as usize];
    lowerer.coerce(v, vt, Ty::I64)
}

/// `url.encode_query(query[, plus][, safe])` (#1965). `query` is a `dict[str,str]`
/// (hash order) or an ordered `list[(str,str)]` (caller order preserved). With no
/// options over a dict the existing `zap_url_encode_query` path is used verbatim
/// (SigV4-adjacent output unchanged); otherwise the option-aware encoder runs,
/// and the list form is destructured into two parallel `str` lists first. All
/// infallible plain calls returning a `str`.
fn lower_encode_query(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (q, qty) = lowerer.expr(&args[0].value)?;
    let is_list = matches!(qty, Ty::List(_));
    let has_opts = args.len() > 1;
    let d = lowerer.new_value(Ty::Ptr);
    if !is_list && !has_opts {
        // dict, no options: the proven byte-for-byte path.
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: "zap_url_encode_query".to_string(),
            args: vec![q],
        });
        return Ok((d, Ty::Ptr));
    }
    // plus (bool -> i64, default 0) and safe (str, default "").
    let plus = match args.get(1) {
        Some(a) => {
            let (v, _) = lowerer.expr(&a.value)?;
            arg_to_i64(lowerer, v)
        }
        None => lowerer.iconst(Ty::I64, 0),
    };
    let safe = match args.get(2) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => str_const(lowerer, ""),
    };
    if is_list {
        let (keys, vals) = lowerer.build_url_split_pairs(q);
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: "zap_url_encode_pairs".to_string(),
            args: vec![keys, vals, plus, safe],
        });
    } else {
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: "zap_url_encode_query_opt".to_string(),
            args: vec![q, plus, safe],
        });
    }
    Ok((d, Ty::Ptr))
}

/// Lower the five shared query-parse options (#1966) from `args[1..]`, filling
/// each omitted slot with its default: `keep_blank_values=True` (Zap keeps blank
/// values, D-0209 — a documented divergence from Python's `False`),
/// `strict_parsing=False`, `max_num_fields=-1` (no limit), `separator="&"`,
/// `errors="replace"`. The seam binder fills interior holes from the registered
/// SeamDefaults, so a trailing-omitted option simply lands as `None` here.
/// Returns `[keep_blank, strict, max_fields, separator, errors]` as lowered
/// `Value`s (the three flags/limits widened to `int64`, `separator`/`errors` as
/// `str` pointers).
fn lower_parse_opts(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<Vec<Value>, LowerError> {
    let keep_blank = match args.get(1) {
        Some(a) => {
            let (v, _) = lowerer.expr(&a.value)?;
            arg_to_i64(lowerer, v)
        }
        None => lowerer.iconst(Ty::I64, 1),
    };
    let strict = match args.get(2) {
        Some(a) => {
            let (v, _) = lowerer.expr(&a.value)?;
            arg_to_i64(lowerer, v)
        }
        None => lowerer.iconst(Ty::I64, 0),
    };
    let max_fields = match args.get(3) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => lowerer.iconst(Ty::I64, -1),
    };
    let sep = match args.get(4) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => str_const(lowerer, "&"),
    };
    let errors = match args.get(5) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => str_const(lowerer, "replace"),
    };
    Ok(vec![keep_blank, strict, max_fields, sep, errors])
}

/// `url.parse_qsl(q, ...)` -> `list[(str,str)]` (#1966). Throwing call to
/// `zap_url_parse_pairs` (strict / max_num_fields / empty separator / unknown
/// errors raise), returning a 2-element `[keys, vals]` list the IR loop then zips
/// into the interned `(str,str)` tuples.
fn lower_parse_qsl(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (q, _) = lowerer.expr(&args[0].value)?;
    let opts = lower_parse_opts(lowerer, args)?;
    let mut call_args = vec![q];
    call_args.extend(opts);
    let outer = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(outer), "zap_url_parse_pairs", call_args);
    Ok(lowerer.build_url_zip_pairs(outer))
}

/// `url.parse_query(q, ...)` / `url.parse_query_first(q, ...)` (#1966). With no
/// options (the bare one-argument call) the proven infallible path is used
/// verbatim; with any option the throwing `zap_url_parse_query_e` runs. `multi`
/// selects the multimap (`dict[str,list[str]]`) vs first-value (`dict[str,str]`)
/// shape; the dict value element must carry the real nesting so read-back works
/// (#625 / seam-tuple-list-field-types).
fn lower_parse_query(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    multi: bool,
) -> Result<(Value, Ty), LowerError> {
    let val_elem = if multi {
        elem_kind(Ty::List(Elem::Ptr), &lowerer.ctx.nested)?
    } else {
        Elem::Ptr
    };
    let dict_ty = Ty::Dict(Elem::Ptr, val_elem);
    if args.len() == 1 {
        let (q, _) = lowerer.expr(&args[0].value)?;
        let func = if multi {
            "zap_url_parse_query"
        } else {
            "zap_url_parse_query_first"
        };
        let d = lowerer.new_value(dict_ty);
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: func.to_string(),
            args: vec![q],
        });
        return Ok((d, dict_ty));
    }
    let (q, _) = lowerer.expr(&args[0].value)?;
    let opts = lower_parse_opts(lowerer, args)?;
    let multi_v = lowerer.iconst(Ty::I64, if multi { 1 } else { 0 });
    let mut call_args = vec![q];
    call_args.extend(opts);
    call_args.push(multi_v);
    let d = lowerer.new_value(dict_ty);
    lowerer.throwing_call(Some(d), "zap_url_parse_query_e", call_args);
    Ok((d, dict_ty))
}

/// Emit an infallible `zap_url_<field>(s) -> str` getter.
fn str_getter(lowerer: &mut FnLower, func: &str, s: Value) -> Value {
    let v = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(v),
        func: func.to_string(),
        args: vec![s],
    });
    v
}

/// Emit `func(s, allow_frag) -> str` (an option-aware field getter).
fn str_getter_af(lowerer: &mut FnLower, func: &str, s: Value, allow_frag: Value) -> Value {
    let v = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(v),
        func: func.to_string(),
        args: vec![s, allow_frag],
    });
    v
}

/// `url.split(s[, scheme][, allow_fragments])`: parse `s` and build a `UrlParts`
/// value struct, one getter per field. Field order matches `PRELUDE_SRC`:
/// scheme(0), has_authority(1), userinfo(2), host(3), port(4), path(5),
/// query(6), fragment(7), netloc(8). With no options the proven one-argument
/// getters are used; with `scheme=`/`allow_fragments=` (#1967/#1968) the
/// option-aware `*_opt(s[, dflt], allow_frag)` getters run instead (the scheme
/// falls back to the given default, and `allow_fragments=False` keeps `#...` in
/// the path/query).
fn lower_split(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let sid = url_parts_sid(lowerer)?;
    let (s, _) = lowerer.expr(&args[0].value)?;
    let dest = lowerer.new_value(Ty::Struct(sid));

    if args.len() > 1 {
        // Option path: a scheme default (str, "") and allow_fragments (bool, 1).
        let scheme_dflt = match args.get(1) {
            Some(a) => lowerer.expr(&a.value)?.0,
            None => str_const(lowerer, ""),
        };
        let allow_frag = match args.get(2) {
            Some(a) => {
                let (v, _) = lowerer.expr(&a.value)?;
                arg_to_i64(lowerer, v)
            }
            None => lowerer.iconst(Ty::I64, 1),
        };
        // Structural validation first (throwing), honouring allow_frag (#1962).
        lowerer.throwing_call(None, "zap_url_check_opt", vec![s, allow_frag]);
        lowerer.emit(Inst::StructNew { dest, sid });
        // 0: scheme (str) — falls back to the default when the URL has none.
        let scheme = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::Call {
            dest: Some(scheme),
            func: "zap_url_scheme_opt".to_string(),
            args: vec![s, scheme_dflt, allow_frag],
        });
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: 0,
            val: scheme,
        });
        // 1: has_authority (bool) — i64 0/1 normalized to i1.
        let (has_auth, _) = call_bool(lowerer, "zap_url_has_authority_opt", vec![s, allow_frag]);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: 1,
            val: has_auth,
        });
        // 2/3: userinfo / host (str).
        let userinfo = str_getter_af(lowerer, "zap_url_userinfo_opt", s, allow_frag);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: 2,
            val: userinfo,
        });
        let host = str_getter_af(lowerer, "zap_url_host_opt", s, allow_frag);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: 3,
            val: host,
        });
        // 4: port (int64) — the throwing validator.
        let port = lowerer.new_value(Ty::I64);
        lowerer.throwing_call(Some(port), "zap_url_port_opt", vec![s, allow_frag]);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: 4,
            val: port,
        });
        // 5/6/7: path / query / fragment (str) — these differ under allow_frag.
        let path = str_getter_af(lowerer, "zap_url_path_opt", s, allow_frag);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: 5,
            val: path,
        });
        let query = str_getter_af(lowerer, "zap_url_query_opt", s, allow_frag);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: 6,
            val: query,
        });
        let fragment = str_getter_af(lowerer, "zap_url_fragment_opt", s, allow_frag);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: 7,
            val: fragment,
        });
        // 8: netloc (str) — the raw authority (#1967).
        let netloc = str_getter_af(lowerer, "zap_url_netloc_opt", s, allow_frag);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: 8,
            val: netloc,
        });
        return Ok((dest, Ty::Struct(sid)));
    }

    // No-option path (unchanged from #970/#1962), plus the new netloc field.
    // Validate the authority structure first (#1962): a malformed bracketed host
    // raises a catchable ValueError before any field is read. Throwing call.
    lowerer.throwing_call(None, "zap_url_check", vec![s]);
    lowerer.emit(Inst::StructNew { dest, sid });

    // 0: scheme (str).
    let scheme = str_getter(lowerer, SCHEME, s);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: scheme,
    });

    // 1: has_authority (bool) — C int64 0/1 normalized to i1.
    let (has_auth, _) = call_bool(lowerer, "zap_url_has_authority", vec![s]);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 1,
        val: has_auth,
    });

    // 2: userinfo (str).
    let userinfo = str_getter(lowerer, USERINFO, s);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 2,
        val: userinfo,
    });

    // 3: host (str).
    let host = str_getter(lowerer, HOST, s);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 3,
        val: host,
    });

    // 4: port (int64, -1 absent) — the validating gate: a present but invalid
    // port raises a catchable ValueError, so emit it as a throwing call.
    let port = lowerer.new_value(Ty::I64);
    lowerer.throwing_call(Some(port), "zap_url_port", vec![s]);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 4,
        val: port,
    });

    // 5: path (str).
    let path = str_getter(lowerer, PATH, s);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 5,
        val: path,
    });

    // 6: query (str).
    let query = str_getter(lowerer, QUERY, s);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 6,
        val: query,
    });

    // 7: fragment (str).
    let fragment = str_getter(lowerer, FRAGMENT, s);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 7,
        val: fragment,
    });

    // 8: netloc (str) — the raw authority slice (#1967).
    let netloc = str_getter(lowerer, "zap_url_netloc", s);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 8,
        val: netloc,
    });

    Ok((dest, Ty::Struct(sid)))
}

/// `url.build(parts)`: read the eight `UrlParts` fields and reassemble. The
/// `i1` `has_authority` is widened to the `int64` the runtime takes.
fn lower_build(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<(Value, Ty), LowerError> {
    let sid = url_parts_sid(lowerer)?;
    let (base, _) = lowerer.expr(&arg.value)?;
    let scheme = lowerer.field_get(base, sid, 0, Ty::Ptr);
    let has_auth_i1 = lowerer.field_get(base, sid, 1, Ty::I1);
    let has_auth = lowerer.coerce(has_auth_i1, Ty::I1, Ty::I64);
    let userinfo = lowerer.field_get(base, sid, 2, Ty::Ptr);
    let host = lowerer.field_get(base, sid, 3, Ty::Ptr);
    let port = lowerer.field_get(base, sid, 4, Ty::I64);
    let path = lowerer.field_get(base, sid, 5, Ty::Ptr);
    let query = lowerer.field_get(base, sid, 6, Ty::Ptr);
    let fragment = lowerer.field_get(base, sid, 7, Ty::Ptr);
    let d = lowerer.new_value(Ty::Ptr);
    // `zap_url_build` raises a catchable ValueError for an out-of-range port
    // (#1959), so it is a throwing call.
    lowerer.throwing_call(
        Some(d),
        "zap_url_build",
        vec![
            scheme, has_auth, userinfo, host, port, path, query, fragment,
        ],
    );
    Ok((d, Ty::Ptr))
}

/// Resolve a prelude value-struct id by name (injected by the parser whenever
/// the `url` surface is used).
fn struct_sid(lowerer: &FnLower, name: &str) -> Result<u32, LowerError> {
    lowerer.ctx.ids.get(name).copied().ok_or_else(|| {
        err(format!(
            "{name} struct unavailable (built-in prelude missing)"
        ))
    })
}

/// `url.defrag(s) -> Defrag{url, fragment}` (#1968). Structural check first
/// (throwing), then the fragment-stripped URL and the fragment compose the
/// 2-field `Defrag` value struct.
fn lower_defrag(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let sid = struct_sid(lowerer, "Defrag")?;
    let (s, _) = lowerer.expr(&args[0].value)?;
    lowerer.throwing_call(None, "zap_url_check", vec![s]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    let url_v = str_getter(lowerer, "zap_url_defrag_url", s);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: url_v,
    });
    let frag_v = str_getter(lowerer, FRAGMENT, s);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 1,
        val: frag_v,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// `url.parse(s[, scheme][, allow_fragments]) -> ParseResult` (#1968): like
/// `url.split` but with the legacy `;params` component (CPython ParseResult).
/// Field order matches PRELUDE_SRC: scheme(0), has_authority(1), userinfo(2),
/// host(3), port(4), path(5), params(6), query(7), fragment(8), netloc(9). Path
/// has its `;params` stripped (uses_params schemes only); `params` holds it.
fn lower_parse(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let sid = struct_sid(lowerer, "ParseResult")?;
    let (s, _) = lowerer.expr(&args[0].value)?;
    let scheme_dflt = match args.get(1) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => str_const(lowerer, ""),
    };
    let allow_frag = match args.get(2) {
        Some(a) => {
            let (v, _) = lowerer.expr(&a.value)?;
            arg_to_i64(lowerer, v)
        }
        None => lowerer.iconst(Ty::I64, 1),
    };
    lowerer.throwing_call(None, "zap_url_check_opt", vec![s, allow_frag]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    let scheme = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(scheme),
        func: "zap_url_scheme_opt".to_string(),
        args: vec![s, scheme_dflt, allow_frag],
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: scheme,
    });
    let (has_auth, _) = call_bool(lowerer, "zap_url_has_authority_opt", vec![s, allow_frag]);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 1,
        val: has_auth,
    });
    let userinfo = str_getter_af(lowerer, "zap_url_userinfo_opt", s, allow_frag);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 2,
        val: userinfo,
    });
    let host = str_getter_af(lowerer, "zap_url_host_opt", s, allow_frag);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 3,
        val: host,
    });
    let port = lowerer.new_value(Ty::I64);
    lowerer.throwing_call(Some(port), "zap_url_port_opt", vec![s, allow_frag]);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 4,
        val: port,
    });
    let path = str_getter_af(lowerer, "zap_url_pr_path", s, allow_frag);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 5,
        val: path,
    });
    let params = str_getter_af(lowerer, "zap_url_pr_params", s, allow_frag);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 6,
        val: params,
    });
    let query = str_getter_af(lowerer, "zap_url_query_opt", s, allow_frag);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 7,
        val: query,
    });
    let fragment = str_getter_af(lowerer, "zap_url_fragment_opt", s, allow_frag);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 8,
        val: fragment,
    });
    let netloc = str_getter_af(lowerer, "zap_url_netloc_opt", s, allow_frag);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 9,
        val: netloc,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// `url.unparse(parts: ParseResult) -> str` (#1968): reinsert `params` into the
/// path (`path;params`), then reassemble via `zap_url_build` (urlunsplit). The
/// `has_authority` bit is widened to the int64 the runtime takes; `netloc`
/// (field 9) is not needed — `build` reconstructs the authority from the parts.
fn lower_unparse(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<(Value, Ty), LowerError> {
    let sid = struct_sid(lowerer, "ParseResult")?;
    let (base, _) = lowerer.expr(&arg.value)?;
    let scheme = lowerer.field_get(base, sid, 0, Ty::Ptr);
    let has_auth_i1 = lowerer.field_get(base, sid, 1, Ty::I1);
    let has_auth = lowerer.coerce(has_auth_i1, Ty::I1, Ty::I64);
    let userinfo = lowerer.field_get(base, sid, 2, Ty::Ptr);
    let host = lowerer.field_get(base, sid, 3, Ty::Ptr);
    let port = lowerer.field_get(base, sid, 4, Ty::I64);
    let path = lowerer.field_get(base, sid, 5, Ty::Ptr);
    let params = lowerer.field_get(base, sid, 6, Ty::Ptr);
    let query = lowerer.field_get(base, sid, 7, Ty::Ptr);
    let fragment = lowerer.field_get(base, sid, 8, Ty::Ptr);
    let pwp = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(pwp),
        func: "zap_url_join_params".to_string(),
        args: vec![path, params],
    });
    let d = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(
        Some(d),
        "zap_url_build",
        vec![scheme, has_auth, userinfo, host, port, pwp, query, fragment],
    );
    Ok((d, Ty::Ptr))
}

/// `url.join(base, ref[, allow_fragments]) -> str` (#1961, allow_fragments
/// #1968). Throwing (a malformed bracketed host raises). With `allow_fragments`
/// supplied, the option-aware `zap_url_join_ex` runs.
fn lower_join(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (base, _) = lowerer.expr(&args[0].value)?;
    let (refv, _) = lowerer.expr(&args[1].value)?;
    let d = lowerer.new_value(Ty::Ptr);
    if let Some(a) = args.get(2) {
        let (v, _) = lowerer.expr(&a.value)?;
        let allow_frag = arg_to_i64(lowerer, v);
        lowerer.throwing_call(Some(d), "zap_url_join_ex", vec![base, refv, allow_frag]);
    } else {
        lowerer.throwing_call(Some(d), "zap_url_join", vec![base, refv]);
    }
    Ok((d, Ty::Ptr))
}

/// Emit an infallible runtime call returning a value of IR type `ret`, from the
/// (already lowered) argument values. The `ret` must match the collection shape
/// so a later `auto` binding indexes/iterates it correctly: the query readers
/// return a dict (keys + values are reference words — `Elem::Ptr`), everything
/// else a `str` (`Ty::Ptr`).
fn plain_call(lowerer: &mut FnLower, func: &str, args: Vec<Value>, ret: Ty) -> (Value, Ty) {
    let d = lowerer.new_value(ret);
    lowerer.emit(Inst::Call {
        dest: Some(d),
        func: func.to_string(),
        args,
    });
    (d, ret)
}

/// `url.unquote(s[, errors])` / `url.unquote_plus(s[, errors])` (#1242). The
/// `errors` keyword selects the UTF-8 decode mode for the percent-decoded octets
/// ("replace" — the default — substitutes U+FFFD for invalid UTF-8, Python
/// `urllib.parse.unquote` parity; "strict" raises a catchable error on invalid
/// UTF-8 like `str(bytes)`). When `errors` is omitted the seam binder leaves the
/// trailing slot absent, so we fall back to the one-arg entry point — itself the
/// replace decode, identical to `errors="replace"`. That default path never
/// raises, so it is a plain call; the `errors=`-bearing form is a throwing call
/// because `errors="strict"` can raise a `ValueError` and an unrecognized
/// `errors` name raises a `LookupError`.
fn lower_unquote(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    plus: bool,
) -> Result<(Value, Ty), LowerError> {
    let (s, _) = lowerer.expr(&args[0].value)?;
    let d = lowerer.new_value(Ty::Ptr);
    if let Some(errors_arg) = args.get(1) {
        let (errors, _) = lowerer.expr(&errors_arg.value)?;
        let func = if plus {
            "zap_url_unquote_plus_e"
        } else {
            "zap_url_unquote_e"
        };
        lowerer.throwing_call(Some(d), func, vec![s, errors]);
    } else {
        let func = if plus {
            "zap_url_unquote_plus"
        } else {
            "zap_url_unquote"
        };
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: func.to_string(),
            args: vec![s],
        });
    }
    Ok((d, Ty::Ptr))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // split / build need the struct-building / field-reading paths; the rest are
    // plain pointer calls over the lowered argument words.
    Ok(Some(match method {
        "split" => lower_split(lowerer, args)?,
        "build" => lower_build(lowerer, &args[0])?,
        "quote" => lower_quote(lowerer, args, false)?,
        "quote_plus" => lower_quote(lowerer, args, true)?,
        "encode_query" => lower_encode_query(lowerer, args)?,
        "unquote" => lower_unquote(lowerer, args, false)?,
        "unquote_plus" => lower_unquote(lowerer, args, true)?,
        "unquote_to_bytes" => {
            // Percent-decode to raw octets returned as `bytes` (no UTF-8 step,
            // no `+` mapping); infallible plain call typed `bytes` (#1964).
            let (s, _) = lowerer.expr(&args[0].value)?;
            let d = lowerer.new_value(Ty::Bytes);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_url_unquote_to_bytes".to_string(),
                args: vec![s],
            });
            (d, Ty::Bytes)
        }
        "parse_query" => lower_parse_query(lowerer, args, true)?,
        "parse_query_first" => lower_parse_query(lowerer, args, false)?,
        "parse_qsl" => lower_parse_qsl(lowerer, args)?,
        "defrag" => lower_defrag(lowerer, args)?,
        "parse" => lower_parse(lowerer, args)?,
        "unparse" => lower_unparse(lowerer, &args[0])?,
        "join" => lower_join(lowerer, args)?,
        _ => {
            let a = lower_args(lowerer, args)?;
            match method {
                "quote_path" => plain_call(lowerer, "zap_url_quote_path", a, Ty::Ptr),
                "canonical_query" => plain_call(lowerer, "zap_url_canonical_query", a, Ty::Ptr),
                // WHATWG accessor helpers backing UrlParts.hostname()/username()/
                // password() (#1967). All infallible: str->str or str->int64.
                "_lower" => plain_call(lowerer, "zap_url_lower", a, Ty::Ptr),
                "_ui_has" => plain_call(lowerer, "zap_url_ui_has", a, Ty::I64),
                "_ui_user" => plain_call(lowerer, "zap_url_ui_user", a, Ty::Ptr),
                "_ui_has_pass" => plain_call(lowerer, "zap_url_ui_has_pass", a, Ty::I64),
                "_ui_pass" => plain_call(lowerer, "zap_url_ui_pass", a, Ty::Ptr),
                "encode_query_multi" => {
                    plain_call(lowerer, "zap_url_encode_query_multi", a, Ty::Ptr)
                }
                _ => return Ok(None),
            }
        }
    }))
}
