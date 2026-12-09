//! Lower the NumPy-shaped FFT seam to catchable runtime calls (D-0187).

use zapc_syntax::ast;
use zapc_syntax::seam_sigs::{is_omitted_seam_expr, seam_method_params};

use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "fft", lower };

fn optional(arg: Option<&ast::Arg>) -> Option<&ast::Expr> {
    arg.map(|arg| &arg.value)
        .filter(|expr| !matches!(expr, ast::Expr::None(_)) && !is_omitted_seam_expr(expr))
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

fn integer_arg(
    lowerer: &mut FnLower,
    expr: Option<&ast::Expr>,
    default: i64,
) -> Result<Value, LowerError> {
    match expr {
        Some(expr) => {
            let (value, ty) = lowerer.expr(expr)?;
            as_length(lowerer, value, ty)
        }
        None => Ok(lowerer.iconst(Ty::I64, default)),
    }
}

fn sequence_arg(lowerer: &mut FnLower, expr: Option<&ast::Expr>) -> Result<Value, LowerError> {
    let Some(expr) = expr else {
        let dest = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::NullConst { dest });
        return Ok(dest);
    };
    let (value, ty) = lowerer.expr(expr)?;
    match ty {
        Ty::List(Elem::I64) | Ty::VarTuple(Elem::I64) => Ok(value),
        Ty::Struct(sid) => {
            let fields = lowerer
                .plain_tuple_fields(sid)
                .ok_or_else(|| err("fft shape and axes must be integer sequences"))?;
            let list = lowerer.new_value(Ty::List(Elem::I64));
            lowerer.emit(Inst::Call {
                dest: Some(list),
                func: "zap_list_new".into(),
                args: vec![],
            });
            for (i, ty) in fields.into_iter().enumerate() {
                let field = lowerer.field_get(value, sid, i as u32, ty);
                let word = as_length(lowerer, field, ty)?;
                lowerer.emit(Inst::Call {
                    dest: None,
                    func: "zap_list_push_i64".into(),
                    args: vec![list, word],
                });
            }
            Ok(list)
        }
        _ if matches!(expr, ast::Expr::List(items, _) if items.is_empty()) => Ok(value),
        _ => Err(err("fft shape and axes must lower to integer sequences")),
    }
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
    let (runtime, operands, out) = match method {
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
            (
                format!("zap_fft_{method}"),
                vec![n, d],
                Ty::Array(Dtype::F64, 1),
            )
        }
        _ => {
            let Ty::Array(_, rank) = ty else {
                return Err(err("fft operand must lower to an array"));
            };
            // Mode words are shared with ZapFftKind in runtime/fft.inc.c.
            let kind = match method {
                "fft" | "fft2" | "fftn" => 0,
                "ifft" | "ifft2" | "ifftn" => 1,
                "rfft" => 2,
                "irfft" => 3,
                _ => unreachable!("registered FFT transform"),
            };
            let mode = lowerer.iconst(Ty::I64, kind);
            let dtype = if kind == 3 {
                Dtype::F64
            } else {
                Dtype::Complex
            };
            let (runtime, operands) = if params[1] == "n" {
                let length = optional(args.get(1));
                let n = integer_arg(lowerer, length, 0)?;
                let has_n = lowerer.iconst(Ty::I64, i64::from(length.is_some()));
                let axis = integer_arg(lowerer, optional(args.get(2)), -1)?;
                let norm = norm_code(lowerer, args.get(3))?;
                ("zap_fft_1d", vec![a, n, has_n, axis, norm, mode])
            } else {
                let sizes = sequence_arg(lowerer, optional(args.get(1)))?;
                let axes = sequence_arg(lowerer, optional(args.get(2)))?;
                let default_two = method.ends_with('2')
                    && args
                        .get(2)
                        .is_none_or(|arg| is_omitted_seam_expr(&arg.value));
                let default_two = lowerer.iconst(Ty::I64, i64::from(default_two));
                let norm = norm_code(lowerer, args.get(3))?;
                ("zap_fft_nd", vec![a, sizes, axes, default_two, norm, mode])
            };
            (runtime.to_string(), operands, Ty::Array(dtype, rank))
        }
    };
    let dest = lowerer.new_value(out);
    lowerer.throwing_call(Some(dest), &runtime, operands);
    Ok(Some((dest, out)))
}
