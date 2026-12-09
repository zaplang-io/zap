//! Semantic checks for the NumPy-shaped FFT seam (D-0187).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, ArgSpread, Expr};
use zapc_syntax::seam_sigs::{is_omitted_seam_expr, seam_method_params};
use zapc_syntax::span::Span;

use super::{check_seam_arity, ModuleCheck};
use crate::{expr_span, Checker, Dtype, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "fft", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    let params = seam_method_params("fft", method)?;
    check_seam_arity(checker, "fft", method, args.len(), 1, params.len(), span);
    let mut rank = None;
    let mut input_dtype = None;
    for (arg, param) in args.iter().zip(params) {
        if !matches!(arg.spread, ArgSpread::None) {
            checker.error(
                ErrorCode::ZAP4023,
                "fft calls do not support argument unpacking",
                arg.span,
            );
        }
        if is_omitted_seam_expr(&arg.value) {
            continue;
        }
        let ty = checker.infer(&arg.value);
        let is_none = matches!(arg.value, Expr::None(_));
        let (valid, expected) = match *param {
            "a" | "x" => {
                if let Ty::Array(dtype, nd) = ty {
                    rank = nd;
                    input_dtype = dtype;
                }
                (
                    !is_none && matches!(ty, Ty::Array(..) | Ty::Unknown),
                    "a numeric array",
                )
            }
            "n" => {
                let optional = !method.ends_with("freq");
                let valid = if is_none {
                    optional
                } else {
                    fits_i64(&ty) || ty == Ty::Unknown
                };
                (
                    valid,
                    if optional {
                        "an int64-compatible integer or None"
                    } else {
                        "an int64-compatible integer"
                    },
                )
            }
            "axis" => (
                fits_i64(&ty) || (!is_none && ty == Ty::Unknown),
                "an int64-compatible integer",
            ),
            "s" | "axes" => {
                let valid = is_none
                    || (method.ends_with("shift") && fits_i64(&ty))
                    || match &ty {
                        Ty::Tuple(fields) => fields.iter().all(fits_i64),
                        Ty::List(elem) | Ty::VarTuple(elem) => {
                            fits_i64(elem) || **elem == Ty::Unknown
                        }
                        Ty::Unknown => true,
                        _ => false,
                    };
                (
                    valid,
                    if method.ends_with("shift") {
                        "an integer, integer tuple, integer list, or None"
                    } else {
                        "an integer tuple, integer list, or None"
                    },
                )
            }
            "d" => (
                !is_none && (ty == Ty::Unknown || (ty.is_numeric() && ty != Ty::Complex)),
                "a real number",
            ),
            "norm" => {
                check_norm(checker, method, &arg.value, &ty);
                continue;
            }
            _ => unreachable!("FFT signature parameter"),
        };
        if !valid {
            checker.error(
                ErrorCode::ZAP4024,
                format!("fft.{method}() {param} expects {expected}"),
                expr_span(&arg.value),
            );
        }
    }
    for arg in args.iter().skip(params.len()) {
        checker.infer(&arg.value);
    }
    let (dtype, rank) = match method {
        "fftfreq" | "rfftfreq" => (Some(Dtype::F64), Some(1)),
        "irfft" | "irfft2" | "irfftn" | "hfft" => (Some(Dtype::F64), rank),
        "fftshift" | "ifftshift" => (input_dtype, rank),
        _ => (Some(Dtype::Complex), rank),
    };
    Some(Ty::Array(dtype, rank))
}

// Lengths and axes use the signed int64 runtime ABI. A uint64 can exceed
// that range and be reinterpreted as negative during lowering.
fn fits_i64(ty: &Ty) -> bool {
    ty.is_signed_int() || matches!(ty, Ty::UntypedInt | Ty::Uint8 | Ty::Uint16 | Ty::Uint32)
}

// Keep the accepted literals aligned with norm_code in lowering and with
// zap_fft_norm, which validates computed strings at runtime.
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
