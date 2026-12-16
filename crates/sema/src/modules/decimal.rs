//! `decimal` module — sema (type-check) facet (ticket #981, #981).
//!
//! Decimal stores an exact bigint coefficient and a decimal exponent. Integer
//! input is lossless. A float requires the explicit from_float conversion.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{ModuleCheck, ModuleConst};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "decimal",
    check,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "decimal",
    const_ty: |name| {
        zapc_syntax::seam_sigs::DECIMAL_ROUNDING_MODES
            .contains(&name)
            .then_some(Ty::Str)
    },
};

/// The prelude `Decimal` reference struct type.
fn decimal_ty() -> Ty {
    Ty::Named("Decimal".to_string(), vec![])
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    if method == "_eval" {
        if !checker.in_internal_fn {
            return None;
        }
        if args.len() != 6 || args.iter().any(|arg| arg.name.is_some()) {
            checker.error(
                ErrorCode::ZAP4025,
                "internal Decimal evaluation takes six positional arguments",
                span,
            );
            return Some(Ty::Str);
        }
        for (arg, expected) in
            args.iter()
                .zip([Ty::Str, Ty::Str, Ty::Str, Ty::Str, Ty::Int64, Ty::Str])
        {
            let actual = checker.infer(&arg.value);
            if !checker.coercible(&actual, &expected) {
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
        return Some(Ty::Str);
    }
    let (min, max) = match method {
        "Decimal" => (0, 1),
        "from_float" => (1, 1),
        _ => return None,
    };
    if !(min..=max).contains(&args.len()) {
        let arity = if min == 0 {
            "zero or one argument"
        } else {
            "one argument"
        };
        checker.error(
            ErrorCode::ZAP4025,
            format!("decimal.{method} takes {arity}, found {}", args.len()),
            span,
        );
        for arg in args {
            checker.infer(&arg.value);
        }
        return Some(decimal_ty());
    }
    let Some(arg) = args.first() else {
        return Some(decimal_ty());
    };
    let ty = checker.infer(&arg.value);
    if ty.is_int() || ty == Ty::Unknown {
        return Some(decimal_ty());
    }
    let message = match (method, &ty) {
        ("Decimal", Ty::Str) => return Some(decimal_ty()),
        ("Decimal", Ty::Named(name, _)) if name == "Decimal" => return Some(decimal_ty()),
        ("from_float", Ty::Float32 | Ty::Float64 | Ty::UntypedFloat) => return Some(decimal_ty()),
        ("Decimal", Ty::Float32 | Ty::Float64 | Ty::UntypedFloat) =>
            "decimal.Decimal() refuses a float argument: use a str for exact input or decimal.from_float(x) for the explicit float conversion".to_string(),
        ("Decimal", _) => format!("decimal.Decimal() expects a str, integer or Decimal, found {}", ty.display()),
        _ => format!("decimal.from_float() expects a float or integer, found {}", ty.display()),
    };
    checker.error(ErrorCode::ZAP4024, message, expr_span(&arg.value));
    Some(decimal_ty())
}
