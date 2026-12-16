//! `json` module — sema facet (ticket #100/#131, D-0059).
//!
//! Native JSON. The public surface is `json.loads(str|bytes) -> JsonValue` (the
//! dynamic DOM; `JsonValue` is the compiler-known prelude enum). The tree build
//! lives in Zap prelude functions (see `zapc_syntax::parser::PRELUDE_SRC`) that
//! drive a C tokenizer through the internal `json._lex_*` cursor primitives, so
//! JSON<->JsonValue construction stays in compiler-emitted code and the runtime
//! never depends on the `JsonValue` layout. `json.dumps` and the typed
//! `@derive(Json)` codec are follow-up slices (D-0059).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{assignable, expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "json",
    check,
};

/// Require a `str`/`bytes` argument (both share the `ZapStr` layout); infer it
/// regardless so it is still type-checked.
fn expect_strbytes(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if !assignable(&t, &Ty::Str) && !assignable(&t, &Ty::Bytes) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "{func}() expects a str or bytes argument, found {}",
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

fn check_type(checker: &mut Checker, arg: &Arg, name: &str, types: &[Ty]) {
    let actual = checker.infer(&arg.value);
    if !types.iter().any(|ty| assignable(&actual, ty)) {
        let expected = types
            .iter()
            .map(Ty::display)
            .collect::<Vec<_>>()
            .join(" or ");
        checker.error(
            ErrorCode::ZAP4024,
            format!("json {name} expects {expected}, found {}", actual.display()),
            expr_span(&arg.value),
        );
    }
}

fn check_format(checker: &mut Checker, args: &[Arg]) {
    for (index, arg) in args.iter().enumerate() {
        match index {
            0 if matches!(arg.value, zapc_syntax::ast::Expr::None(_)) => {}
            0 => check_type(checker, arg, "indent", &[Ty::Str, Ty::Int64]),
            1 if matches!(arg.value, zapc_syntax::ast::Expr::None(_)) => {}
            1 => check_type(
                checker,
                arg,
                "separators",
                &[Ty::Tuple(vec![Ty::Str, Ty::Str])],
            ),
            2 => check_type(checker, arg, "sort_keys", &[Ty::Bool]),
            3 => check_type(checker, arg, "ensure_ascii", &[Ty::Bool]),
            _ => unreachable!(),
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The underscore-prefixed primitives (`_lex_*`, `_escape`, `_i64_str`,
    // `_f64_str`, `_obj_keys`, `_join`) are the internal tokenizer/serializer
    // seam the prelude DOM builders and `JsonScanner` drive. They take raw,
    // unchecked cursor/handle/list values and sidestep the public API's
    // invariants (a hand-made "cursor" would make the C tokenizer read memory it
    // does not own — #1799), so user code must not reach them. Outside a
    // compiler-internal (prelude-origin) body, fall through to `None` so the
    // registry raises the uniform "module 'json' has no function '…'" error,
    // exactly as if the primitive did not exist (it does not, for user code).
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    match method {
        // json.loads(s: str|bytes, parse_float: str = "float") -> JsonValue (the
        // dynamic DOM). `parse_float` (#1806) selects how a fraction/exponent
        // number literal is carried: the default `"float"` keeps a lossy
        // `JsonValue.Float(float64)` (CPython's default), and `"decimal"` reads it
        // into an exact `JsonValue.Decimal(Decimal)` — the typed-DOM analogue of
        // CPython's `parse_float=Decimal`. Integers are ALWAYS exact
        // (`JsonValue.Int(bigint)`) and need no hook, so there is deliberately no
        // `parse_int`. The seam binder (seam_sigs.rs) fills the omitted trailing
        // optional, so `json.loads(s)` still type-checks as one argument.
        "loads" => {
            if args.is_empty() || args.len() > 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "json.loads(s, parse_float=\"float\") takes 1 or 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
            } else {
                expect_strbytes(checker, "loads", &args[0]);
                if args.len() == 2 {
                    let t = checker.infer(&args[1].value);
                    if !assignable(&t, &Ty::Str) {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!(
                                "json.loads() parse_float expects a str \
                                 (\"float\" or \"decimal\"), found {}",
                                t.display()
                            ),
                            expr_span(&args[1].value),
                        );
                    }
                }
            }
            Some(Ty::Named("JsonValue".to_string(), vec![]))
        }
        // json.scan(s: str|bytes) -> JsonScanner (a pull Iterator[JsonToken]).
        "scan" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("json.scan(s) takes 1 argument, found {}", args.len()),
                    span,
                );
            } else {
                expect_strbytes(checker, "scan", &args[0]);
            }
            Some(Ty::Named("JsonScanner".to_string(), vec![]))
        }
        "dumps" => {
            if args.is_empty() || args.len() > 5 {
                checker.error(
                    ErrorCode::ZAP4025,
                    "json.dumps() takes one value and up to four keyword options".to_string(),
                    span,
                );
            } else {
                check_type(
                    checker,
                    &args[0],
                    "value",
                    &[Ty::Named("JsonValue".to_string(), vec![])],
                );
                check_format(checker, &args[1..]);
            }
            Some(Ty::Str)
        }
        // Internal serializer helpers (driven by the prelude writer).
        // json._escape(s: str) -> str (quoted + JSON-escaped).
        "_escape" | "_escape_fmt" => {
            for arg in args {
                checker.infer(&arg.value);
            }
            Some(Ty::Str)
        }
        // json._i64_str(i) -> str ; json._f64_str(f) -> str (number formatting).
        "_i64_str" | "_f64_str" => {
            if args.len() == 1 {
                checker.infer(&args[0].value);
            }
            Some(Ty::Str)
        }
        // json._obj_keys(m) -> list[str] (an object's keys, for iteration).
        "_obj_keys" => {
            if args.len() == 1 {
                checker.infer(&args[0].value);
            }
            Some(Ty::List(Box::new(Ty::Str)))
        }
        // json._join(parts: list[str]) -> str (concatenate fragments).
        "_join" => {
            if args.len() == 1 {
                checker.infer(&args[0].value);
            }
            Some(Ty::Str)
        }
        // Internal tokenizer-cursor primitives (driven by the prelude builders).
        // json._lex_new(s: str|bytes) -> bytes (opaque cursor handle).
        "_lex_new" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("json._lex_new(s) takes 1 argument, found {}", args.len()),
                    span,
                );
            } else {
                expect_strbytes(checker, "_lex_new", &args[0]);
            }
            Some(Ty::Bytes)
        }
        // json._lex_next(h) -> int64 token kind; json._lex_int(h) -> int64.
        "_lex_next" | "_lex_int" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("json.{method}(h) takes 1 argument, found {}", args.len()),
                    span,
                );
            } else {
                checker.infer(&args[0].value);
            }
            Some(Ty::Int64)
        }
        // json._lex_float(h) -> float64.
        "_lex_float" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("json._lex_float(h) takes 1 argument, found {}", args.len()),
                    span,
                );
            } else {
                checker.infer(&args[0].value);
            }
            Some(Ty::Float64)
        }
        // json._lex_num(h) -> str: the raw text of the current number token
        // (#1806), fed to `bigint(text)` / `Decimal(text)` for exact decode.
        "_lex_num" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("json._lex_num(h) takes 1 argument, found {}", args.len()),
                    span,
                );
            } else {
                checker.infer(&args[0].value);
            }
            Some(Ty::Str)
        }
        // json._lex_str(h) -> str.
        "_lex_str" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("json._lex_str(h) takes 1 argument, found {}", args.len()),
                    span,
                );
            } else {
                checker.infer(&args[0].value);
            }
            Some(Ty::Str)
        }
        _ => None,
    }
}
