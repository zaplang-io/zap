//! `xml` module — sema facet (ticket #351, D-0085).
//!
//! Content parsing accepts str or bytes. The prelude owns the public DOM,
//! iteration, file and serialization APIs. This facet types its internal
//! tokenizer and escaping calls.

use zapc_diag::ErrorCode;
use zapc_sema_types::NativeHandleKind;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{assignable, expr_span, Checker, Ty};

const CURSOR: Ty = Ty::NativeHandle(NativeHandleKind::XmlCursor);

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "xml", check };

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

/// One-argument arity check (infers the argument regardless of arity).
fn expect_one(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    if args.len() != 1 {
        checker.error(
            ErrorCode::ZAP4025,
            format!("xml.{method}() takes 1 argument, found {}", args.len()),
            span,
        );
    }
    for a in args {
        checker.infer(&a.value);
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The underscore-prefixed primitives (`_lex_new`, `_lex_next`, `_lex_name`,
    // `_lex_value`, `_esc_text`, `_esc_attr`, `_join`) are the internal
    // tokenizer/serializer seam the prelude DOM builders (`__xml_parse` /
    // `__xml_build`) and the dumps walk drive. They take a raw, unchecked cursor
    // handle and sidestep the public API's invariants: a hand-made "cursor" would
    // make the C tokenizer read memory it does not own (the retained-interior-
    // pointer hazard — #2115/#2166, the xml sibling of the json seam #1799). User
    // code must not reach them. Outside a compiler-internal (prelude-origin) body,
    // fall through to `None` so the registry raises the uniform "module 'xml' has
    // no function '…'" error (ZAP3003), exactly as if the primitive did not exist
    // (it does not, for user code).
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    match method {
        // xml.parse(s: str|bytes) -> XmlElement (the DOM root).
        "parse" | "fromstring" | "XML" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("xml.parse(s) takes 1 argument, found {}", args.len()),
                    span,
                );
            } else {
                expect_strbytes(checker, "parse", &args[0]);
            }
            Some(Ty::Named("XmlElement".to_string(), vec![]))
        }
        // Internal tokenizer cursor over string or byte input.
        "_lex_new" => {
            if args.len() != 2 {
                checker.error(ErrorCode::ZAP4025, "xml._lex_new() takes 2 arguments", span);
            } else {
                expect_strbytes(checker, "_lex_new", &args[0]);
                checker.infer(&args[1].value);
            }
            Some(CURSOR)
        }
        // xml._lex_next(h) -> int64 token kind.
        "_lex_next" => {
            expect_one(checker, method, args, span);
            Some(Ty::Int64)
        }
        // xml._lex_name(h) -> str ; xml._lex_value(h) -> str (current token).
        "_lex_name" | "_lex_value" => {
            expect_one(checker, method, args, span);
            Some(Ty::Str)
        }
        "_lex_offset" => {
            expect_one(checker, method, args, span);
            Some(Ty::Int64)
        }
        "_lex_fail" => {
            if args.len() != 4 {
                checker.error(
                    ErrorCode::ZAP4025,
                    "xml._lex_fail() takes 4 arguments",
                    span,
                );
            }
            for arg in args {
                checker.infer(&arg.value);
            }
            Some(Ty::Unit)
        }
        "_valid_name" => {
            expect_one(checker, method, args, span);
            Some(Ty::Bool)
        }
        "_stream_new" => {
            if !args.is_empty() {
                checker.error(
                    ErrorCode::ZAP4025,
                    "xml._stream_new() takes no arguments",
                    span,
                );
            }
            Some(CURSOR)
        }
        "_stream_feed" => {
            if args.len() != 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    "xml._stream_feed() takes 3 arguments",
                    span,
                );
            }
            for arg in args {
                checker.infer(&arg.value);
            }
            Some(Ty::Unit)
        }
        // xml._stream_encoding(cursor, mode) selects a caller-chosen codec.
        "_stream_encoding" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    "xml._stream_encoding() takes 2 arguments",
                    span,
                );
            }
            for arg in args {
                checker.infer(&arg.value);
            }
            Some(Ty::Unit)
        }
        // Serializer helpers: text/attribute escaping and fragment join.
        "_esc_text" | "_esc_attr" | "_join" => {
            expect_one(checker, method, args, span);
            Some(Ty::Str)
        }
        _ => None,
    }
}
