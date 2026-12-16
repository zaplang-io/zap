//! Static types for the signal module.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::parser::{signal_is_reserved, signal_number};
use zapc_syntax::span::Span;

use super::{ModuleCheck, ModuleConst};
use crate::{expr_span, Checker, Ty};

const DISPOSITION: &str = "$signal_disposition";

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "signal",
    check,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "signal",
    const_ty: |name| match name {
        "SIG_DFL" | "SIG_IGN" => Some(disposition()),
        "NSIG" | "ITIMER_REAL" | "ITIMER_VIRTUAL" | "ITIMER_PROF" => Some(Ty::Int64),
        _ if signal_number(name).is_some() => Some(signal()),
        _ => None,
    },
};

fn disposition() -> Ty {
    Ty::Named(DISPOSITION.into(), vec![])
}

fn signal() -> Ty {
    Ty::Named("Signal".into(), vec![])
}

fn expect(checker: &mut Checker, arg: &Arg, expected: Ty) {
    let actual = checker.infer(&arg.value);
    if actual != expected && actual != Ty::Unknown {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "expected {}, found {}",
                expected.display(),
                actual.display()
            ),
            expr_span(&arg.value),
        );
    }
}

pub(crate) fn check_subscription(checker: &mut Checker, expr: &Expr) {
    if let Expr::Attr { base, name, .. } = expr {
        if matches!(base.as_ref(), Expr::Name(n, _) if n == "Signal" || n == "signal" ||
            checker.module_aliases.get(n).is_some_and(|module| module == "signal"))
            && signal_number(name).is_some_and(signal_is_reserved)
        {
            checker.error(
                ErrorCode::ZAP4024,
                format!("{name} is reserved or uncatchable"),
                expr_span(expr),
            );
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    let channel = Ty::Chan(Box::new(signal()));
    let (min, max, result) = match method {
        "valid_signals" => (0, 0, Ty::Set(Box::new(signal()))),
        "strsignal" => (1, 1, Ty::Str),
        "Signals" => (1, 1, signal()),
        "notify" => (1, 1, channel.clone()),
        "stop" => (1, 1, Ty::Bool),
        "getsignal" => (1, 1, disposition()),
        "signal" => (2, 2, disposition()),
        "raise_signal" => (1, 1, Ty::Unit),
        "alarm" => (1, 1, Ty::Int64),
        "setitimer" => (2, 3, Ty::Tuple(vec![Ty::Float64, Ty::Float64])),
        "getitimer" => (1, 1, Ty::Tuple(vec![Ty::Float64, Ty::Float64])),
        _ => return None,
    };
    if !(min..=max).contains(&args.len())
        || (method != "notify" && args.iter().any(|arg| arg.name.is_some()))
    {
        checker.error(
            ErrorCode::ZAP4025,
            format!("invalid positional arguments for signal.{method}"),
            span,
        );
        return Some(result);
    }
    if method == "stop" {
        expect(checker, &args[0], channel);
    } else if matches!(method, "Signals" | "alarm" | "setitimer" | "getitimer") {
        let actual = checker.infer(&args[0].value);
        if !actual.is_int() && actual != Ty::Unknown {
            checker.error(
                ErrorCode::ZAP4024,
                format!("signal.{method} expects an integer first argument"),
                expr_span(&args[0].value),
            );
        }
        for arg in &args[1..] {
            let ty = checker.infer(&arg.value);
            if (!ty.is_numeric() || matches!(ty, Ty::Complex)) && ty != Ty::Unknown {
                checker.error(
                    ErrorCode::ZAP4024,
                    "timer duration must be real",
                    expr_span(&arg.value),
                );
            }
        }
    } else if method != "valid_signals" {
        expect(checker, &args[0], signal());
        if matches!(method, "notify" | "signal") {
            check_subscription(checker, &args[0].value);
        }
    }
    if method == "signal" {
        let value = &args[1].value;
        let is_handler = matches!(value, Expr::Name(name, _) if checker.lookup(name).is_none()
        && checker.sigs.get(name).is_some_and(|sig| {
            sig.ret == Ty::Unit && sig.params.len() == 1 && sig.params[0].ty == signal()
                && !sig.params[0].variadic && !sig.params[0].kwargs && !sig.params[0].keyword_only
        }));
        if !is_handler {
            let actual = checker.infer(value);
            if actual != disposition() && actual != Ty::Unknown {
                checker.error(ErrorCode::ZAP4024,
                    "expected a signal disposition or a top-level handler taking one Signal and returning None",
                    expr_span(value));
            }
        }
    }
    Some(result)
}
