//! Type checking for exact rational constructors.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "fractions",
    check,
};

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    let (min, max) = match method {
        "Fraction" => (0, 2),
        "from_float" | "from_decimal" => (1, 1),
        _ => return None,
    };
    let result = Ty::Named("Fraction".to_string(), vec![]);
    if !(min..=max).contains(&args.len()) {
        let arity = if min == 0 {
            "up to two arguments"
        } else {
            "one argument"
        };
        checker.error(
            ErrorCode::ZAP4025,
            format!("fractions.{method} expects {arity}, got {}", args.len()),
            span,
        );
        for arg in args {
            checker.infer(&arg.value);
        }
        return Some(result);
    }

    let pair = args
        .get(1)
        .is_some_and(|a| !matches!(a.value, Expr::None(_)));
    for (index, arg) in args.iter().enumerate() {
        if index == 1 && !pair {
            continue;
        }
        if matches!(arg.value, Expr::None(_)) {
            checker.error(
                ErrorCode::ZAP4024,
                format!("fractions.{method} requires a value, found None"),
                expr_span(&arg.value),
            );
            continue;
        }
        let ty = checker.infer(&arg.value);
        if ty.is_int() || matches!(ty, Ty::Bool | Ty::Unknown) {
            continue;
        }
        let float = matches!(ty, Ty::Float32 | Ty::Float64 | Ty::UntypedFloat);
        let message = match method {
            "Fraction" if float => {
                "fractions.Fraction() requires exact input. Use a str for a decimal value or fractions.from_float(f) for the exact binary float value".to_string()
            }
            "Fraction" if checker.is_fraction(&ty) => continue,
            "Fraction" if !pair && (ty == Ty::Str || checker.is_decimal(&ty)) => continue,
            "from_float" if float => continue,
            "from_decimal" if checker.is_decimal(&ty) => continue,
            "Fraction" if pair => format!("both Fraction components must be rational, got {}", ty.display()),
            "Fraction" => format!("fractions.Fraction() expects an integer, str, Fraction or Decimal, got {}", ty.display()),
            "from_float" => format!("fractions.from_float() expects a float or integer, got {}", ty.display()),
            _ => format!("fractions.from_decimal() expects a Decimal or integer, got {}", ty.display()),
        };
        checker.error(ErrorCode::ZAP4024, message, expr_span(&arg.value));
    }
    Some(result)
}
