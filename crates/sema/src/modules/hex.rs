//! Hex codec semantics (#337, #1932).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::seam_sigs::is_omitted_seam_expr;
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "hex", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    Some(match method {
        "encode" => check_encode(checker, "hex.encode", args, span),
        "decode" => check_decode(checker, "hex.decode", args, span),
        _ => return None,
    })
}

fn check_data(checker: &mut Checker, func: &str, arg: &Arg) {
    let ty = checker.infer(&arg.value);
    if matches!(arg.value, Expr::None(_))
        || !matches!(
            ty,
            Ty::Str | Ty::Bytes | Ty::ByteArray | Ty::BytesView | Ty::Unknown
        )
    {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "{func}() expects str, bytes, bytearray, or bytesview, found {}",
                ty.display()
            ),
            expr_span(&arg.value),
        );
    }
}

pub(super) fn check_encode(checker: &mut Checker, func: &str, args: &[Arg], span: Span) -> Ty {
    if !(1..=3).contains(&args.len()) {
        checker.error(
            ErrorCode::ZAP4025,
            format!("{func}() takes 1 to 3 arguments, found {}", args.len()),
            span,
        );
    }
    if let Some(data) = args.first() {
        check_data(checker, func, data);
    }
    check_separator_args(checker, func, args.get(1..).unwrap_or_default());
    Ty::Str
}

fn check_separator_args(checker: &mut Checker, func: &str, args: &[Arg]) {
    if let Some(sep) = args.first().filter(|a| !is_omitted_seam_expr(&a.value)) {
        let ty = checker.infer(&sep.value);
        if matches!(sep.value, Expr::None(_)) || !matches!(ty, Ty::Str | Ty::Bytes | Ty::Unknown) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "{func}() expects a str or bytes separator, found {}",
                    ty.display()
                ),
                expr_span(&sep.value),
            );
        }
    }
    if let Some(count) = args.get(1) {
        // `bytes_per_sep` groups the output with `sep`, so it is meaningless
        // without one: CPython has no such call form (`sep`/`bytes_per_sep` are
        // positional-only, so a lone `bytes_per_sep` is a `TypeError`). Because
        // Zap binds them by keyword, diagnose the combination explicitly rather
        // than silently emitting ungrouped hex (#1932 review).
        let separator_omitted = args
            .first()
            .map_or(true, |a| is_omitted_seam_expr(&a.value));
        if separator_omitted {
            checker.error(
                ErrorCode::ZAP4025,
                format!("{func}() bytes_per_sep requires a sep separator"),
                expr_span(&count.value),
            );
        }
        let ty = checker.infer(&count.value);
        if matches!(count.value, Expr::None(_))
            || !(ty.is_signed_int()
                || matches!(
                    ty,
                    Ty::UntypedInt | Ty::Uint8 | Ty::Uint16 | Ty::Uint32 | Ty::Unknown
                ))
        {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "{func}() expects a bytes_per_sep representable as int64, found {}",
                    ty.display()
                ),
                expr_span(&count.value),
            );
        }
    }
    for arg in args.iter().skip(2) {
        checker.infer(&arg.value);
    }
}

pub(super) fn check_decode(checker: &mut Checker, func: &str, args: &[Arg], span: Span) -> Ty {
    if args.len() != 1 {
        checker.error(
            ErrorCode::ZAP4025,
            format!("{func}() takes 1 argument, found {}", args.len()),
            span,
        );
    }
    for arg in args {
        check_data(checker, func, arg);
    }
    Ty::Bytes
}

pub(crate) fn check_method(checker: &mut Checker, receiver: &str, args: &[Arg], span: Span) -> Ty {
    let params = zapc_syntax::seam_sigs::seam_method_params(receiver, "hex")
        .expect("binary hex method signature");
    let args = super::bind_seam_args(checker, receiver, "hex", params, args, span, false);
    let func = format!("{receiver}.hex");
    if args.len() > 2 {
        checker.error(
            ErrorCode::ZAP4025,
            format!("{func}() takes at most 2 arguments, found {}", args.len()),
            span,
        );
    }
    check_separator_args(checker, &func, &args);
    Ty::Str
}

pub(crate) fn check_fromhex(checker: &mut Checker, receiver: &str, args: &[Arg], span: Span) -> Ty {
    if args.len() != 1 {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "{receiver}.fromhex() takes 1 argument, found {}",
                args.len()
            ),
            span,
        );
    }
    for arg in args {
        if arg.name.is_some() {
            checker.error(
                ErrorCode::ZAP4023,
                format!("{receiver}.fromhex() takes a positional argument"),
                arg.span,
            );
        }
        let ty = checker.infer(&arg.value);
        if matches!(arg.value, Expr::None(_)) || !matches!(ty, Ty::Str | Ty::Unknown) {
            checker.error(
                ErrorCode::ZAP4024,
                format!("{receiver}.fromhex() expects a str, found {}", ty.display()),
                expr_span(&arg.value),
            );
        }
    }
    if receiver == "bytearray" {
        Ty::ByteArray
    } else {
        Ty::Bytes
    }
}
