//! `signal` module — lowering facet (ticket #77, D-0058).

use zapc_syntax::ast;

use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "signal",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        // signal.notify(Signal) -> channel[Signal]. The argument is a tier-1
        // `Signal`, i.e. its backing i64 = the OS signal number; the channel
        // uses the same word ABI as an ordinary channel[Signal].
        "notify" => {
            if args.len() != 1 {
                return Err(err("signal.notify(sig) takes exactly one argument"));
            }
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let signo = lowerer.coerce(v, vt, Ty::I64);
            let signal = lowerer
                .ctx
                .enums
                .get("Signal")
                .ok_or_else(|| err("missing Signal enum"))?;
            let ty = Ty::Chan(Elem::Enum(signal.enum_id));
            let ch = lowerer.new_value(ty);
            lowerer.emit(Inst::Call {
                dest: Some(ch),
                func: "zap_signal_notify".to_string(),
                args: vec![signo],
            });
            Ok(Some((ch, ty)))
        }
        _ => Ok(None),
    }
}
