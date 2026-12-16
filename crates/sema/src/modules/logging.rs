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

use super::{check_seam_arity, expect_typed_args, ModuleCheck, ModuleConst};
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
pub(crate) const LOGGER: &str = "$logging_logger";

fn logger_ty() -> Ty {
    Ty::Named(LOGGER.into(), vec![])
}

pub(crate) fn is_logger(ty: &Ty) -> bool {
    matches!(ty, Ty::Named(name, _) if name == LOGGER)
}

pub(crate) const HANDLER: &str = "$logging_handler";

fn handler_ty() -> Ty {
    Ty::Named(HANDLER.into(), vec![])
}

pub(crate) fn is_handler(ty: &Ty) -> bool {
    matches!(ty, Ty::Named(name, _) if name == HANDLER)
}

pub(crate) const FORMATTER: &str = "$logging_formatter";
pub(crate) const FILTER: &str = "$logging_filter";
pub(crate) const RECORD: &str = "$logging_record";

fn object_type(name: &str) -> Ty {
    Ty::Named(name.into(), vec![])
}

pub(crate) fn record_kind(ty: &Ty) -> Option<&'static str> {
    match ty {
        Ty::Named(name, _) => match name.as_str() {
            FORMATTER => Some("Formatter"),
            FILTER => Some("Filter"),
            RECORD => Some("LogRecord"),
            _ => None,
        },
        _ => None,
    }
}

fn const_ty(name: &str) -> Option<Ty> {
    match name {
        "root" => Some(logger_ty()),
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
    if let Some((result, types, callbacks)) = extension_constructor(method) {
        check_seam_arity(
            checker,
            "logging",
            method,
            args.len(),
            usize::from(method == "Handler"),
            types.len() + callbacks.len(),
            span,
        );
        let prefix = args.len().min(types.len());
        // The constructor's complete arity was checked above. Allowing zero
        // here keeps diagnostics about individual prefix arguments independent.
        expect_typed_args(checker, "logging", method, &args[..prefix], 0, &types, span);
        for (arg, callback) in args.iter().skip(prefix).zip(callbacks) {
            check_callback(checker, arg, callback, method != "Handler");
        }
        return Some(object_type(result));
    }
    if method == "basicConfig" {
        let level = args.first().map(|a| checker.infer(&a.value));
        let mut types = [
            if level == Some(Ty::Str) {
                Ty::Str
            } else {
                Ty::Int64
            },
            Ty::Str,
            Ty::Str,
            Ty::Str,
            Ty::Str,
            Ty::Int64,
            Ty::List(Box::new(handler_ty())),
            Ty::Bool,
            Ty::Str,
        ];
        for (arg, ty) in args.iter().zip(&mut types).take(7) {
            if matches!(arg.value, Expr::None(_)) {
                *ty = Ty::Optional(Box::new(ty.clone()));
            }
        }
        if let Some(Arg {
            value: Expr::List(elements, _),
            ..
        }) = args.get(6)
        {
            if elements.is_empty() {
                types[6] = checker.infer(&args[6].value);
            }
        }
        expect_typed_args(checker, "logging", method, args, 0, &types, span);
        return Some(Ty::Unit);
    }
    if method == "getLogger" {
        expect_typed_args(
            checker,
            "logging",
            method,
            args,
            0,
            &[
                if args
                    .first()
                    .is_some_and(|a| matches!(a.value, Expr::None(_)))
                {
                    Ty::Optional(Box::new(Ty::Str))
                } else {
                    Ty::Str
                },
            ],
            span,
        );
        return Some(logger_ty());
    }
    let fields = Ty::List(Box::new(Ty::Str));
    let formats = [Ty::Str, fields];
    let (min, types, result): (usize, &[Ty], Ty) = match method {
        "LogRecord" => (
            3,
            &[Ty::Str, Ty::Int64, Ty::Str, Ty::Str, Ty::Int64, Ty::Str],
            object_type(RECORD),
        ),
        "setUtc" => (1, &[Ty::Bool], Ty::Unit),
        "shutdown" => (0, &[], Ty::Unit),
        "StreamHandler" => (0, &[Ty::Int64], handler_ty()),
        "FileHandler" => (1, &[Ty::Str, Ty::Str], handler_ty()),
        "RotatingFileHandler" => (1, &[Ty::Str, Ty::Str, Ty::Int64, Ty::Int64], handler_ty()),
        "NullHandler" => (0, &[], handler_ty()),
        "getHandlerByName" => (1, &[Ty::Str], Ty::Optional(Box::new(handler_ty()))),
        "getHandlerNames" => (0, &[], Ty::Set(Box::new(Ty::Str))),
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

#[derive(Clone, Copy)]
enum Callback {
    Emit,
    Render,
    Predicate,
    Transform,
}

type ExtensionConstructor = (&'static str, Vec<Ty>, &'static [Callback]);

fn extension_constructor(method: &str) -> Option<ExtensionConstructor> {
    Some(match method {
        "Handler" => (HANDLER, vec![], &[Callback::Emit]),
        "Formatter" => (
            FORMATTER,
            vec![
                Ty::Optional(Box::new(Ty::Str)),
                Ty::Optional(Box::new(Ty::Str)),
                Ty::Str,
                Ty::Optional(Box::new(Ty::Bool)),
                Ty::Optional(Box::new(Ty::List(Box::new(Ty::Str)))),
            ],
            &[Callback::Render],
        ),
        "Filter" => (
            FILTER,
            vec![Ty::Str, Ty::Optional(Box::new(Ty::Str))],
            &[Callback::Predicate, Callback::Transform],
        ),
        _ => return None,
    })
}

fn check_callback(checker: &mut Checker, arg: &Arg, callback: &Callback, optional: bool) {
    if optional && matches!(arg.value, Expr::None(_)) {
        return;
    }
    let record = object_type(RECORD);
    let (params, result, description) = match callback {
        Callback::Emit => (
            vec![record, Ty::Str],
            Ty::Unit,
            "fn(logging.LogRecord, str)",
        ),
        Callback::Render => (vec![record], Ty::Str, "fn(logging.LogRecord) -> str"),
        Callback::Predicate => (vec![record], Ty::Bool, "fn(logging.LogRecord) -> bool"),
        Callback::Transform => (
            vec![record.clone()],
            record,
            "fn(logging.LogRecord) -> logging.LogRecord",
        ),
    };
    let valid = if let Expr::Lambda {
        params: names,
        body,
        ..
    } = &arg.value
    {
        if names.len() == params.len() {
            checker.push_scope();
            for (name, ty) in names.iter().zip(params) {
                checker.declare(name, ty, arg.span);
            }
            let actual = checker.infer(body);
            checker.pop_scope();
            actual == result || actual == Ty::Unknown
        } else {
            false
        }
    } else {
        match checker.infer(&arg.value) {
            Ty::Func(sig) => {
                sig.params.iter().map(|param| &param.ty).eq(params.iter()) && sig.ret == result
            }
            Ty::Unknown => !matches!(arg.value, Expr::None(_)),
            _ => false,
        }
    };
    if !valid {
        let (code, label) = match &arg.name {
            Some(name) => (ErrorCode::ZAP4022, format!("keyword argument '{name}'")),
            None => (ErrorCode::ZAP4021, "logging callback".to_owned()),
        };
        checker.error(
            code,
            format!("{label} must have type {description}"),
            arg.span,
        );
    }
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

pub(crate) fn check_logger_method(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    span: Span,
) -> Ty {
    if let Some((_, required)) = logging_emitter(method) {
        check_emitter(checker, method, args, span, required);
        return Ty::Unit;
    }
    let module = if seam_method_params("logging.Logger", method).is_some() {
        "logging.Logger"
    } else {
        "logging"
    };
    if let Some(params) = seam_method_params(module, method) {
        let args = super::bind_seam_args(checker, module, method, params, args, span, true);
        let handler = [handler_ty()];
        let filter = [object_type(FILTER)];
        let (types, result): (&[Ty], Ty) = match method {
            "addFilter" | "removeFilter" => (&filter, Ty::Unit),
            "hasHandlers" => (&[], Ty::Bool),
            "addHandler" | "removeHandler" => (&handler, Ty::Unit),
            "getName" => (&[], Ty::Str),
            "getParent" => (&[], logger_ty()),
            "getChild" => (&[Ty::Str], logger_ty()),
            "getChildren" => (&[], Ty::List(Box::new(logger_ty()))),
            "setPropagate" | "setDisabled" => (&[Ty::Bool], Ty::Unit),
            "getPropagate" | "getDisabled" => (&[], Ty::Bool),
            "setLevel" | "set_level"
                if args
                    .first()
                    .is_some_and(|a| checker.infer(&a.value) == Ty::Str) =>
            {
                (&[Ty::Str], Ty::Unit)
            }
            "setLevel" | "set_level" => (&[Ty::Int64], Ty::Unit),
            "getEffectiveLevel" | "get_level" => (&[], Ty::Int64),
            "isEnabledFor" | "is_enabled_for" => (&[Ty::Int64], Ty::Bool),
            _ => return unknown_method(checker, "Logger", method, &args, span),
        };
        expect_typed_args(checker, module, method, &args, types.len(), types, span);
        return result;
    }
    unknown_method(checker, "Logger", method, args, span)
}

fn unknown_method(
    checker: &mut Checker,
    class: &str,
    method: &str,
    args: &[Arg],
    span: Span,
) -> Ty {
    for arg in args {
        checker.infer(&arg.value);
    }
    checker.error(
        ErrorCode::ZAP4080,
        format!("logging.{class} has no method '{method}'"),
        span,
    );
    Ty::Unknown
}

pub(crate) fn check_handler_method(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    span: Span,
) -> Ty {
    let module = "logging.Handler";
    let Some(params) = seam_method_params(module, method) else {
        return unknown_method(checker, "Handler", method, args, span);
    };
    let args = super::bind_seam_args(checker, module, method, params, args, span, true);
    let filter = [object_type(FILTER)];
    let formatter = [object_type(FORMATTER)];
    let (types, result): (&[Ty], Ty) = match method {
        "addFilter" | "removeFilter" => (&filter, Ty::Unit),
        "setFormatter" => (&formatter, Ty::Unit),
        "setLevel"
            if args
                .first()
                .is_some_and(|a| checker.infer(&a.value) == Ty::Str) =>
        {
            (&[Ty::Str], Ty::Unit)
        }
        "setLevel" => (&[Ty::Int64], Ty::Unit),
        "setFormat" | "setName" | "setTerminator" => (&[Ty::Str], Ty::Unit),
        "getName" | "getTerminator" => (&[], Ty::Str),
        "isClosed" => (&[], Ty::Bool),
        "flush" | "close" => (&[], Ty::Unit),
        _ => return unknown_method(checker, "Handler", method, &args, span),
    };
    expect_typed_args(checker, module, method, &args, types.len(), types, span);
    result
}

pub(crate) fn check_record_method(
    checker: &mut Checker,
    class: &str,
    method: &str,
    args: &[Arg],
    span: Span,
) -> Ty {
    let module = format!("logging.{class}");
    let Some(params) = seam_method_params(&module, method) else {
        return unknown_method(checker, class, method, args, span);
    };
    let args = super::bind_seam_args(checker, &module, method, params, args, span, true);
    let record = [object_type(RECORD)];
    let (types, result): (&[Ty], Ty) = match (class, method) {
        ("Formatter", "format" | "formatTime" | "formatException") => (&record, Ty::Str),
        ("Formatter", "usesTime") => (&[], Ty::Bool),
        ("Formatter", "setUtc") => (&[Ty::Bool], Ty::Unit),
        ("Filter", "filter") => (&record, Ty::Bool),
        ("LogRecord", "getMessage" | "getName") => (&[], Ty::Str),
        ("LogRecord", "getLevel") => (&[], Ty::Int64),
        ("LogRecord", "getField") => (&[Ty::Str], Ty::Str),
        ("LogRecord", "withMessage") => (&[Ty::Str], object_type(RECORD)),
        _ => return unknown_method(checker, class, method, &args, span),
    };
    expect_typed_args(checker, &module, method, &args, types.len(), types, span);
    result
}
