//! Lower the NumPy-shaped FFT seam to catchable runtime calls (D-0187).

use zapc_syntax::ast;
use zapc_syntax::seam_sigs::seam_method_params;

use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "fft", lower };

fn optional(arg: Option<&ast::Arg>) -> Option<&ast::Expr> {
    arg.map(|arg| &arg.value)
        .filter(|expr| !matches!(expr, ast::Expr::None(_)))
}

fn norm_code(lowerer: &mut FnLower, arg: Option<&ast::Arg>) -> Result<Value, LowerError> {
    match optional(arg) {
        None => Ok(lowerer.iconst(Ty::I64, 0)),
        Some(ast::Expr::Str {
            value,
            fstring: false,
            bytes: false,
            ..
        }) => {
            let code = match value.as_str() {
                "backward" => 0,
                "ortho" => 1,
                "forward" => 2,
                _ => return Err(err("invalid fft normalization")),
            };
            Ok(lowerer.iconst(Ty::I64, code))
        }
        Some(expr) => {
            let (v, _) = lowerer.expr(expr)?;
            let dest = lowerer.new_value(Ty::I64);
            lowerer.throwing_call(Some(dest), "zap_fft_norm", vec![v]);
            Ok(dest)
        }
    }
}

fn as_length(lowerer: &mut FnLower, value: Value, ty: Ty) -> Result<Value, LowerError> {
    if !matches!(
        ty,
        Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64 | Ty::U8 | Ty::U16 | Ty::U32
    ) {
        return Err(err("fft length must lower to an int64-compatible integer"));
    }
    Ok(lowerer.coerce(value, ty, Ty::I64))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let Some(params) = seam_method_params("fft", method) else {
        return Ok(None);
    };
    let first = args.first().ok_or_else(|| err("missing fft argument"))?;
    let (a, ty) = lowerer.expr(&first.value)?;
    let (operands, out) = match method {
        "fftfreq" | "rfftfreq" => {
            let n = as_length(lowerer, a, ty)?;
            let d = match optional(args.get(1)) {
                Some(expr) => {
                    let (v, t) = lowerer.expr(expr)?;
                    if !t.is_float() && t.int_width().is_none() && t != Ty::Bigint {
                        return Err(err("fft spacing must lower to a real number"));
                    }
                    lowerer.coerce(v, t, Ty::F64)
                }
                None => lowerer.fconst(Ty::F64, 1.0),
            };
            (vec![n, d], Ty::Array(Dtype::F64, 1))
        }
        _ => {
            let Ty::Array(_, rank) = ty else {
                return Err(err("fft operand must lower to an array"));
            };
            let mut operands = vec![a];
            if method == "irfft" {
                let length = optional(args.get(1));
                let n = match length {
                    Some(expr) => {
                        let (v, t) = lowerer.expr(expr)?;
                        as_length(lowerer, v, t)?
                    }
                    None => lowerer.iconst(Ty::I64, 0),
                };
                operands.push(n);
                operands.push(lowerer.iconst(Ty::I64, i64::from(length.is_some())));
            }
            operands.push(norm_code(lowerer, args.get(params.len() - 1))?);
            let (dtype, rank) = match method {
                "irfft" => (Dtype::F64, 1),
                "rfft" => (Dtype::Complex, 1),
                _ => (Dtype::Complex, rank),
            };
            (operands, Ty::Array(dtype, rank))
        }
    };
    let dest = lowerer.new_value(out);
    lowerer.throwing_call(Some(dest), &format!("zap_fft_{method}"), operands);
    Ok(Some((dest, out)))
}
