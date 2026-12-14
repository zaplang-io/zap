//! `decimal` module — lowering facet (ticket #981, #981).
//!
//! Constructors build the prelude Decimal over bigint. Text and explicit
//! float input use the prelude parser and can raise ValueError.

use zapc_syntax::ast;

use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "decimal",
    lower,
};

/// The id of the prelude `Decimal` struct (injected when a program names the
/// `decimal` module or the struct — see `references_prelude`).
fn decimal_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("Decimal")
        .copied()
        .ok_or_else(|| err("Decimal struct unavailable (built-in prelude missing)"))
}

impl FnLower<'_> {
    /// Construct a Decimal from any integer width without narrowing.
    pub(crate) fn decimal_from_integer(&mut self, value: Value, ty: Ty, sid: u32) -> Value {
        let coeff = self.coerce(value, ty, Ty::Bigint);
        let dest = self.new_value(Ty::Struct(sid));
        self.emit(Inst::Call {
            dest: Some(dest),
            func: "__decimal_from_int".to_string(),
            args: vec![coeff],
        });
        dest
    }
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if !matches!(method, "Decimal" | "from_float") {
        return Ok(None);
    }
    let sid = decimal_sid(lowerer)?;
    let result_ty = Ty::Struct(sid);
    let (value, ty) = if let Some(arg) = args.first() {
        lowerer.expr(&arg.value)?
    } else if method == "Decimal" {
        (lowerer.iconst(Ty::I64, 0), Ty::I64)
    } else {
        return Err(err("decimal.from_float takes one argument"));
    };
    let result = match ty {
        Ty::Struct(id) if id == sid && method == "Decimal" => value,
        ty if ty == Ty::Bigint || (ty.int_width().is_some() && ty != Ty::Char && ty != Ty::I1) => {
            lowerer.decimal_from_integer(value, ty, sid)
        }
        Ty::Ptr if method == "Decimal" => {
            let dest = lowerer.new_value(result_ty);
            lowerer.throwing_call(Some(dest), "__decimal_parse", vec![value]);
            dest
        }
        ty if method == "from_float" && ty.is_float() => {
            let value = lowerer.coerce(value, ty, Ty::F64);
            let dest = lowerer.new_value(result_ty);
            lowerer.throwing_call(Some(dest), "__decimal_from_float", vec![value]);
            dest
        }
        _ => return Err(err("invalid decimal constructor argument")),
    };
    Ok(Some((result, result_ty)))
}
