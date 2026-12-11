//! Static types for the signal module.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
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
    const_ty: |name| matches!(name, "SIG_DFL" | "SIG_IGN").then(disposition),
};

fn disposition() -> Ty {
    Ty::Named(DISPOSITION.into())
}

fn signal() -> Ty {
    Ty::Named("Signal".into())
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

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    let channel = Ty::Chan(Box::new(signal()));
    let (arity, result) = match method {
        "notify" => (1, channel.clone()),
        "stop" => (1, Ty::Bool),
        "getsignal" => (1, disposition()),
        "signal" => (2, disposition()),
        _ => return None,
    };
    if args.len() != arity || (method != "notify" && args.iter().any(|arg| arg.name.is_some())) {
        checker.error(
            ErrorCode::ZAP4025,
            format!("signal.{method} takes {arity} positional argument(s)"),
            span,
        );
        return Some(result);
    }
    if method == "stop" {
        expect(checker, &args[0], channel);
    } else {
        expect(checker, &args[0], signal());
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
