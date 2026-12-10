//! `logging` module — sema facet (ticket #101, D-0056).
//!
//! Leveled logging over the `io`/`sys` stderr path (#97). The level thresholds
//! (`logging.DEBUG`/`INFO`/`WARNING`/`ERROR`/`CRITICAL`) are *attributes*
//! (`logging.DEBUG`), not calls, typed by [`const_ty`] through the const sub-
//! registry in `super` (like `math.pi`). Everything else is a method call:
//! the per-level emitters (`debug`/`info`/…), the generic `log(level, msg)`, and
//! the configuration setters (`set_level`/`set_stream`/`set_format`).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, ArgSpread, Expr};
use zapc_syntax::seam_sigs::{logging_emitter, seam_method_params, split_logging_args};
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
        "NOTSET" | "DEBUG" | "INFO" | "WARN" | "WARNING" | "ERROR" | "FATAL" | "CRITICAL" => {
            Some(Ty::Int64)
        }
        _ => None,
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    if let Some((_, required)) = logging_emitter(method) {
        check_emitter(checker, method, args, span, required);
        return Some(Ty::Unit);
    }
    let fields = Ty::List(Box::new(Ty::Str));
    let formats = [Ty::Str, fields];
    let (min, types, result): (usize, &[Ty], Ty) = match method {
        "set_format" => (1, &formats, Ty::Unit),
        "addLevelName" => (2, &[Ty::Int64, Ty::Str], Ty::Unit),
        "set_level" | "setLevel"
            if args
                .first()
                .is_some_and(|a| checker.infer(&a.value) == Ty::Str) =>
        {
            (1, &[Ty::Str], Ty::Unit)
        }
        "set_level" | "setLevel" | "set_stream" => (1, &[Ty::Int64], Ty::Unit),
        "disable" => (0, &[Ty::Int64], Ty::Unit),
        "is_enabled_for" | "isEnabledFor" => (1, &[Ty::Int64], Ty::Bool),
        "get_level" | "getEffectiveLevel" => (0, &[], Ty::Int64),
        "getLevelName" => (1, &[Ty::Int64], Ty::Str),
        "getLevelNamesMapping" => (0, &[], Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Int64))),
        _ => return None,
    };
    expect_typed_args(checker, "logging", method, args, min, types, span);
    Some(result)
}

fn check_emitter(checker: &mut Checker, method: &str, args: &[Arg], span: Span, required: usize) {
    for arg in args {
        if arg.spread != ArgSpread::None {
            checker.error(
                ErrorCode::ZAP4024,
                "logging interpolation takes explicit arguments",
                arg.span,
            );
            return;
        }
    }
    let params = seam_method_params("logging", method).expect("logging emitter signature");
    let (fixed, substitutions) = split_logging_args(args, required);
    let bound = super::bind_seam_args(checker, "logging", method, params, &fixed, span, true);
    let prefix = if required == 1 {
        &[Ty::Str, Ty::Bool][..]
    } else {
        &[Ty::Int64, Ty::Str, Ty::Bool][..]
    };
    expect_typed_args(
        checker,
        "logging",
        method,
        &bound[..bound.len().min(prefix.len())],
        required,
        prefix,
        span,
    );
    if let Some(extra) = bound.get(prefix.len()) {
        let ty = checker.infer(&extra.value);
        let valid = matches!(extra.value, Expr::None(_))
            || matches!(ty, Ty::Dict(key, value) if *key == Ty::Str && matches!(
                *value, Ty::Str | Ty::Int64 | Ty::UntypedInt | Ty::Float64 | Ty::UntypedFloat | Ty::Bool
            ));
        if !valid {
            checker.error(
                ErrorCode::ZAP4022,
                "logging extra must be a str-keyed dict of str, int, float, or bool",
                extra.span,
            );
        }
    }
    for arg in substitutions {
        checker.infer(&arg.value);
    }
}
