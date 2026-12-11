//! Lower signal values and subscriptions to the runtime ABI.

use zapc_syntax::{ast, parser::signal_number};

use super::support::{build_pair, call_bool, call_ret, call_void};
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
    let number = match name {
        "NSIG" => Some(65),
        "ITIMER_REAL" => Some(0),
        "ITIMER_VIRTUAL" => Some(1),
        "ITIMER_PROF" => Some(2),
        _ => None,
    };
    if let Some(number) = number {
        return Some((lowerer.iconst(Ty::I64, number), Ty::I64));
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
        return Ok(Some(call_bool(lowerer, "zap_signal_stop", vec![ch])));
    }
    if matches!(method, "setitimer" | "getitimer") {
        let (which, ty) = lowerer.expr(&args[0].value)?;
        let which = lowerer.coerce(which, ty, Ty::I64);
        let timer = if method == "setitimer" {
            let (delay, ty) = lowerer.expr(&args[1].value)?;
            let delay = lowerer.coerce(delay, ty, Ty::F64);
            let interval = if let Some(arg) = args.get(2) {
                let (value, ty) = lowerer.expr(&arg.value)?;
                lowerer.coerce(value, ty, Ty::F64)
            } else {
                let zero = lowerer.iconst(Ty::I64, 0);
                lowerer.coerce(zero, Ty::I64, Ty::F64)
            };
            call_ret(
                lowerer,
                "zap_signal_setitimer",
                vec![which, delay, interval],
                Ty::Ptr,
                true,
            )
            .0
        } else {
            call_ret(lowerer, "zap_signal_getitimer", vec![which], Ty::Ptr, true).0
        };
        let delay_index = lowerer.iconst(Ty::I64, 0);
        let interval_index = lowerer.iconst(Ty::I64, 1);
        let delay = call_ret(
            lowerer,
            "zap_signal_timer_part",
            vec![timer, delay_index],
            Ty::F64,
            false,
        )
        .0;
        let interval = call_ret(
            lowerer,
            "zap_signal_timer_part",
            vec![timer, interval_index],
            Ty::F64,
            false,
        )
        .0;
        return Ok(Some(build_pair(lowerer, delay, Ty::F64, interval, Ty::F64)));
    }
    if method == "raise_signal" || method == "alarm" {
        let (value, ty) = lowerer.expr(&args[0].value)?;
        let value = lowerer.coerce(value, ty, Ty::I64);
        return Ok(Some(if method == "raise_signal" {
            call_void(lowerer, "zap_signal_send", vec![value], true)
        } else {
            call_ret(lowerer, "zap_signal_alarm", vec![value], Ty::I64, true)
        }));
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
