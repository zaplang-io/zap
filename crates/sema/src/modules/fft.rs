//! Semantic checks for the NumPy-shaped FFT seam (D-0187).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, ArgSpread, Expr};
use zapc_syntax::seam_sigs::seam_method_params;
use zapc_syntax::span::Span;

use super::{check_seam_arity, ModuleCheck};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "fft", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    let params = seam_method_params("fft", method)?;
    check_seam_arity(checker, "fft", method, args.len(), 1, params.len(), span);
    for (index, arg) in args.iter().enumerate() {
        if !matches!(arg.spread, ArgSpread::None) {
            checker.error(
                ErrorCode::ZAP4023,
                "fft calls do not support argument unpacking",
                arg.span,
            );
        }
        let ty = checker.infer(&arg.value);
        if params.get(index) == Some(&"norm") {
            check_norm(checker, method, &arg.value, &ty);
        }
    }
    Some(Ty::Unknown)
}

fn check_norm(checker: &mut Checker, method: &str, expr: &Expr, ty: &Ty) {
    let valid = match expr {
        Expr::None(_) => true,
        Expr::Str {
            fstring: false,
            bytes: false,
            value,
            ..
        } => {
            matches!(value.as_str(), "backward" | "ortho" | "forward")
        }
        _ => matches!(ty, Ty::Str),
    };
    if !valid {
        checker.error(
            ErrorCode::ZAP4024,
            format!("fft.{method}() norm must be \"backward\", \"ortho\", \"forward\", or None"),
            expr_span(expr),
        );
    }
}
