//! Lower the public rational constructors through the prelude.

use zapc_syntax::ast::{Arg, Expr};

use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "fractions",
    lower,
};

fn fraction_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("Fraction")
        .copied()
        .filter(|id| lowerer.ctx.prelude_ids.contains(id))
        .ok_or_else(|| err("Fraction struct unavailable (built-in prelude missing)"))
}

impl FnLower<'_> {
    pub(crate) fn fraction_receiver(&self, ty: Ty) -> Option<u32> {
        let sid = fraction_sid(self).ok()?;
        (ty == Ty::Struct(sid)).then_some(sid)
    }

    pub(crate) fn fraction_from_integer(&mut self, value: Value, ty: Ty, sid: u32) -> Value {
        let numerator = fraction_bigint(self, value, ty);
        let dest = self.new_value(Ty::Struct(sid));
        self.emit(Inst::Call {
            dest: Some(dest),
            func: "__fraction_from_int".to_string(),
            args: vec![numerator],
        });
        dest
    }
}

fn fraction_bigint(lowerer: &mut FnLower, value: Value, ty: Ty) -> Value {
    let (value, ty) = if ty == Ty::I1 {
        (lowerer.coerce(value, ty, Ty::U64), Ty::U64)
    } else {
        (value, ty)
    };
    lowerer.coerce(value, ty, Ty::Bigint)
}

fn integer(ty: Ty) -> bool {
    ty == Ty::Bigint || (ty.int_width().is_some() && ty != Ty::Char)
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if !matches!(method, "Fraction" | "from_float" | "from_decimal") {
        return Ok(None);
    }
    let sid = fraction_sid(lowerer)?;
    let result_ty = Ty::Struct(sid);
    let (value, ty) = match args.first() {
        Some(arg) => lowerer.expr(&arg.value)?,
        None if method == "Fraction" => (lowerer.iconst(Ty::I64, 0), Ty::I64),
        None => return Err(err(format!("fractions.{method} expects one argument"))),
    };
    if let Some(arg) = args
        .get(1)
        .filter(|arg| !matches!(arg.value, Expr::None(_)))
    {
        let (den, den_ty) = lowerer.expr(&arg.value)?;
        if integer(ty) && integer(den_ty) {
            let numerator = fraction_bigint(lowerer, value, ty);
            let denominator = fraction_bigint(lowerer, den, den_ty);
            let dest = lowerer.new_value(result_ty);
            lowerer.throwing_call(Some(dest), "__frac_make", vec![numerator, denominator]);
            return Ok(Some((dest, result_ty)));
        }
        let left = if integer(ty) {
            lowerer.fraction_from_integer(value, ty, sid)
        } else {
            value
        };
        let right = if integer(den_ty) {
            lowerer.fraction_from_integer(den, den_ty, sid)
        } else {
            den
        };
        let result = lowerer.call_dunder(
            sid,
            "__truediv__",
            vec![(left, result_ty), (right, result_ty)],
        )?;
        return Ok(Some(result));
    }

    if integer(ty) {
        return Ok(Some((
            lowerer.fraction_from_integer(value, ty, sid),
            result_ty,
        )));
    }

    let (function, value) = match method {
        "Fraction" if ty == result_ty => return Ok(Some((value, ty))),
        "Fraction" if ty == Ty::Ptr => ("__fraction_parse", value),
        "Fraction" | "from_decimal" if lowerer.decimal_receiver(ty).is_some() => {
            ("__fraction_from_decimal", value)
        }
        "from_float" if ty.is_float() => {
            ("__fraction_from_float", lowerer.coerce(value, ty, Ty::F64))
        }
        _ => return Err(err(format!("invalid argument to fractions.{method}"))),
    };
    let dest = lowerer.new_value(result_ty);
    lowerer.throwing_call(Some(dest), function, vec![value]);
    Ok(Some((dest, result_ty)))
}
