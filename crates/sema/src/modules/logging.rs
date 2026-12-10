//! `logging` module — sema facet (ticket #101, D-0056).
//!
//! Leveled logging over the `io`/`sys` stderr path (#97). The level thresholds
//! (`logging.DEBUG`/`INFO`/`WARNING`/`ERROR`/`CRITICAL`) are *attributes*
//! (`logging.DEBUG`), not calls, typed by [`const_ty`] through the const sub-
//! registry in `super` (like `math.pi`). Everything else is a method call:
//! the per-level emitters (`debug`/`info`/…), the generic `log(level, msg)`, and
//! the configuration setters (`set_level`/`set_stream`/`set_format`).

use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_typed_args, ModuleCheck, ModuleConst};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "logging",
    check,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "logging",
    const_ty,
};

/// Type of a `logging` level threshold accessed as `logging.<name>` (all
/// `int64`, Python's numeric values: DEBUG=10 … CRITICAL=50).
fn const_ty(name: &str) -> Option<Ty> {
    match name {
        "DEBUG" | "INFO" | "WARNING" | "ERROR" | "CRITICAL" => Some(Ty::Int64),
        _ => None,
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    let (types, result): (&[Ty], Ty) = match method {
        "debug" | "info" | "warning" | "error" | "critical" | "set_format" => {
            (&[Ty::Str], Ty::Unit)
        }
        "log" => (&[Ty::Int64, Ty::Str], Ty::Unit),
        "set_level" | "set_stream" => (&[Ty::Int64], Ty::Unit),
        "get_level" => (&[], Ty::Int64),
        _ => return None,
    };
    expect_typed_args(checker, "logging", method, args, types.len(), types, span);
    Some(result)
}
