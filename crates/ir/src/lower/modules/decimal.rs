//! `decimal` module — lowering facet (ticket #981, #981).
//!
//! Constructors build the prelude Decimal over bigint. Text and explicit
//! float input use the prelude parser and can raise ValueError.

use zapc_syntax::ast;

use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "decimal",
    lower,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "decimal",
    lower: |lowerer, name| {
        zapc_syntax::seam_sigs::DECIMAL_ROUNDING_MODES
            .contains(&name)
            .then(|| (lowerer.strconst(name), Ty::Ptr))
    },
};

/// The id of the prelude `Decimal` struct (injected when a program names the
/// `decimal` module or the struct — see `references_prelude`).
fn decimal_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("Decimal")
        .copied()
        .filter(|id| lowerer.ctx.prelude_ids.contains(id))
        .ok_or_else(|| err("Decimal struct unavailable (built-in prelude missing)"))
}

impl FnLower<'_> {
    pub(crate) fn decimal_receiver(&self, ty: Ty) -> Option<u32> {
        let sid = decimal_sid(self).ok()?;
        (ty == Ty::Struct(sid)).then_some(sid)
    }

    /// Return Decimal operands in their original order when exactly one is an integer.
    pub(crate) fn promote_decimal_pair(
        &mut self,
        l: Value,
        lt: Ty,
        r: Value,
        rt: Ty,
    ) -> Option<(Value, Value, u32)> {
        if !self.sigs.contains_key("__decimal_from_int") {
            return None;
        }
        let sid = decimal_sid(self).ok()?;
        let decimal = Ty::Struct(sid);
        if lt == decimal && is_integer(rt) {
            Some((l, self.decimal_from_integer(r, rt, sid), sid))
        } else if rt == decimal && is_integer(lt) {
            Some((self.decimal_from_integer(l, lt, sid), r, sid))
        } else {
            None
        }
    }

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

fn is_integer(ty: Ty) -> bool {
    matches!(
        ty,
        Ty::Bigint | Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64 | Ty::U8 | Ty::U16 | Ty::U32 | Ty::U64
    )
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if method == "_eval" {
        let mut values = Vec::with_capacity(args.len());
        for (arg, expected) in
            args.iter()
                .zip([Ty::Ptr, Ty::Ptr, Ty::Ptr, Ty::Ptr, Ty::I64, Ty::Ptr])
        {
            let (value, actual) = lowerer.expr(&arg.value)?;
            values.push(lowerer.coerce(value, actual, expected));
        }
        let dest = lowerer.new_value(Ty::Ptr);
        lowerer.throwing_call(Some(dest), "zap_decimal_eval", values);
        return Ok(Some((dest, Ty::Ptr)));
    }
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
        ty if is_integer(ty) => lowerer.decimal_from_integer(value, ty, sid),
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
