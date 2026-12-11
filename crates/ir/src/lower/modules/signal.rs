//! Lower signal values and subscriptions to the runtime ABI.

use zapc_syntax::{ast, parser::signal_number};

use super::support::call_ret;
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{FnLower, LowerError};

pub(in crate::lower) const DISPOSITION: &str = "$signal_disposition";

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "signal",
    lower,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "signal",
    lower: constant,
};

fn constant(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    if name == "NSIG" {
        return Some((lowerer.iconst(Ty::I64, 65), Ty::I64));
    }
    if let Some(number) = signal_number(name) {
        let ty = Ty::Enum(lowerer.ctx.enums.get("Signal")?.enum_id);
        return Some((lowerer.iconst(ty, number), ty));
    }
    let mode = match name {
        "SIG_DFL" => 0,
        "SIG_IGN" => 1,
        _ => return None,
    };
    let mode = lowerer.iconst(Ty::I64, mode);
    let ty = Ty::Struct(lowerer.ctx.ids[DISPOSITION]);
    Some(call_ret(
        lowerer,
        "zap_signal_disposition",
        vec![mode],
        ty,
        false,
    ))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let disposition = Ty::Struct(lowerer.ctx.ids[DISPOSITION]);
    if method == "stop" {
        let (ch, _) = lowerer.expr(&args[0].value)?;
        let (stopped, _) = call_ret(lowerer, "zap_signal_stop", vec![ch], Ty::I64, false);
        return Ok(Some((lowerer.coerce(stopped, Ty::I64, Ty::I1), Ty::I1)));
    }
    let Some(signal) = lowerer.ctx.enums.get("Signal") else {
        return Ok(None);
    };
    let (runtime, ty) = match method {
        "valid_signals" => {
            return Ok(Some(call_ret(
                lowerer,
                "zap_signal_valid",
                vec![],
                Ty::Set(Elem::Enum(signal.enum_id)),
                false,
            )))
        }
        "Signals" => ("zap_signal_number", Ty::Enum(signal.enum_id)),
        "strsignal" => ("zap_signal_description", Ty::Ptr),
        "notify" => ("zap_signal_notify", Ty::Chan(Elem::Enum(signal.enum_id))),
        "getsignal" => ("zap_signal_get", disposition),
        "signal" => ("zap_signal_set", disposition),
        _ => return Ok(None),
    };
    let (sig, ty_sig) = lowerer.expr(&args[0].value)?;
    let sig = lowerer.coerce(sig, ty_sig, Ty::I64);
    let mut values = vec![sig];
    if method == "signal" {
        let value = match &args[1].value {
            ast::Expr::Name(name, _)
                if lowerer.lookup(name).is_none() && lowerer.sigs.contains_key(name) =>
            {
                lowerer.signal_handler_address(name, true).0
            }
            value => lowerer.expr(value)?.0,
        };
        values.push(value);
    }
    Ok(Some(call_ret(lowerer, runtime, values, ty, true)))
}
