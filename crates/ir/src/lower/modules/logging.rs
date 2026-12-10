//! `logging` module — lowering facet (ticket #101, D-0056).
//!
//! The per-level emitters (`info`/`warning`/…) lower to the generic
//! `zap_logging_log(level, msg)` with the level prepended as an `i64` constant;
//! `log(level, msg)` passes both through. The level thresholds (`logging.DEBUG`,
//! …) are attributes, lowered by [`const_lower`] via the const sub-registry in
//! `super` (like `math.pi`).

use zapc_syntax::ast;

use super::support::{call_bool, call_ret, call_void, lower_args};
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "logging",
    lower,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "logging",
    lower: const_lower,
};

/// Lower a `logging.<LEVEL>` attribute access to its `i64` threshold value
/// (Python's numeric levels).
fn const_lower(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    let v = level_value(name)?;
    Some((lowerer.iconst(Ty::I64, v), Ty::I64))
}

/// The numeric threshold for a named level, or `None` for an unknown name.
fn level_value(name: &str) -> Option<i64> {
    Some(match name {
        "NOTSET" => 0,
        "DEBUG" => 10,
        "INFO" => 20,
        "WARNING" | "WARN" => 30,
        "ERROR" => 40,
        "CRITICAL" | "FATAL" => 50,
        _ => return None,
    })
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // Per-level emitters: synthesize the level constant, then the lowered `msg`.
    if let Some(level) = match method {
        "debug" | "info" | "warning" | "warn" | "error" | "critical" | "fatal" => {
            level_value(&method.to_ascii_uppercase())
        }
        _ => None,
    } {
        let lvl = lowerer.iconst(Ty::I64, level);
        let mut a = vec![lvl];
        a.extend(lower_args(lowerer, args)?);
        return Ok(Some(call_void(lowerer, "zap_logging_log", a, false)));
    }
    if matches!(method, "set_level" | "setLevel") {
        let (level, ty) = lowerer.expr(&args[0].value)?;
        return Ok(Some(if ty == Ty::Ptr {
            call_void(lowerer, "zap_logging_set_level_name", vec![level], true)
        } else {
            call_void(lowerer, "zap_logging_set_level", vec![level], false)
        }));
    }
    let mut a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        "log" => call_void(lowerer, "zap_logging_log", a, false),
        "disable" => {
            if a.is_empty() {
                a.push(lowerer.iconst(Ty::I64, 50));
            }
            call_void(lowerer, "zap_logging_disable", a, false)
        }
        "isEnabledFor" | "is_enabled_for" => call_bool(lowerer, "zap_logging_enabled", a),
        "get_level" | "getEffectiveLevel" => {
            call_ret(lowerer, "zap_logging_get_level", a, Ty::I64, false)
        }
        "getLevelName" => call_ret(lowerer, "zap_logging_get_level_name", a, Ty::Ptr, false),
        "addLevelName" => call_void(lowerer, "zap_logging_add_level_name", a, false),
        "getLevelNamesMapping" => call_ret(
            lowerer,
            "zap_logging_level_names",
            a,
            Ty::Dict(Elem::Ptr, Elem::I64),
            false,
        ),
        "set_stream" => call_void(lowerer, "zap_logging_set_stream", a, true),
        "set_format" => call_void(lowerer, "zap_logging_set_format", a, true),
        _ => return Ok(None),
    }))
}
