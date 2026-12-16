//! Scalar descriptive statistics over homogeneous iterables (D-0243, #1824).
//! Arithmetic over real numbers returns float64; `Fraction`/`Decimal` inputs
//! keep their numeric type (#1827). Selection retains the iterable's element
//! type. `NormalDist` / `kde` / `kde_random` (#1829/#1830) and the weighted,
//! grouped and ranked APIs (#1828) are bound here and dispatched to the pure-Zap
//! `__stats_*` prelude (`crates/syntax/src/stats_prelude.zap`).
use zapc_diag::ErrorCode;
use zapc_sema_types::{FnSig, ParamInfo};
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::{expect_arg_types, expect_argc, ModuleCheck};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "statistics",
    check,
};

/// A bare first-class function type `fn(params...) -> ret` for a kde closure.
fn fn_ty(params: Vec<Ty>, ret: Ty) -> Ty {
    Ty::Func(Box::new(FnSig {
        params: params
            .into_iter()
            .enumerate()
            .map(|(i, ty)| ParamInfo {
                name: format!("a{i}"),
                ty,
                has_default: false,
                variadic: false,
                kwargs: false,
                keyword_only: false,
                positional_only: false,
            })
            .collect(),
        ret,
    }))
}

fn data_element(checker: &mut Checker, method: &str, arg: &Arg) -> Option<Ty> {
    let ty = checker.infer(&arg.value);
    if !matches!(ty, Ty::Array(..) | Ty::Py) && !matches!(arg.value, Expr::None(_)) {
        if let Some(element) = checker.iterable_elem(&ty) {
            return Some(element);
        }
    }
    checker.error(
        ErrorCode::ZAP4024,
        format!(
            "statistics.{method}() expects an iterable, found {}",
            ty.display()
        ),
        expr_span(&arg.value),
    );
    None
}

/// "Fraction" / "Decimal" when `elem` is one of the exact-numeric value types
/// (#1827); otherwise `None`.
fn exact_numeric(checker: &Checker, elem: &Ty) -> Option<&'static str> {
    if checker.is_fraction(elem) {
        Some("Fraction")
    } else if checker.is_decimal(elem) {
        Some("Decimal")
    } else {
        None
    }
}

fn is_real_elem(elem: &Ty) -> bool {
    elem.is_signed_int()
        || matches!(
            elem,
            Ty::Bool | Ty::UntypedInt | Ty::Float64 | Ty::UntypedFloat | Ty::Unknown
        )
}

/// Validate that data is strictly real (int/bool/float), rejecting Fraction /
/// Decimal — for the float-only surface (grouped median, kde, covariance,
/// correlation, quantiles, regression, weighted means).
fn check_real_data(checker: &mut Checker, method: &str, arg: &Arg) {
    if let Some(elem) = data_element(checker, method, arg) {
        if !is_real_elem(&elem) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "statistics.{method}() expects int, bool or float64 elements, found {}",
                    elem.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
}

/// Validate that a one-input numeric reduction's data is real (int/bool/float),
/// unless it is an exact-numeric list, which the caller handles. Returns the
/// element type when the arg is a well-formed iterable.
fn numeric_or_exact(checker: &mut Checker, method: &str, arg: &Arg) -> Option<Ty> {
    let elem = data_element(checker, method, arg)?;
    if exact_numeric(checker, &elem).is_none() && !is_real_elem(&elem) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "statistics.{method}() expects int, bool, float64, Fraction or Decimal \
                 elements, found {}",
                elem.display()
            ),
            expr_span(&arg.value),
        );
    }
    Some(elem)
}

const FIXED_INTS: &[Ty] = &[
    Ty::Int64,
    Ty::Int32,
    Ty::Int16,
    Ty::Int8,
    Ty::Uint64,
    Ty::Uint32,
    Ty::Uint16,
    Ty::Uint8,
    Ty::Usize,
];

fn named(name: &str) -> Ty {
    Ty::Named(name.to_string(), vec![])
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // `NormalDist(mu=0.0, sigma=1.0)` (#1829): a value object. Both arguments
        // are optional real scalars; the result is the prelude struct.
        "NormalDist" => {
            let reals: &[Ty] = &[
                Ty::Int64,
                Ty::Int32,
                Ty::Int16,
                Ty::Int8,
                Ty::Float64,
                Ty::Float32,
                Ty::UntypedInt,
                Ty::UntypedFloat,
            ];
            expect_arg_types(checker, "statistics", method, args, 0, 2, span, |_| {
                Some(reals)
            });
            Some(named("NormalDist"))
        }
        // `from_samples` reached via the NormalDist associated function in the
        // prelude, so there is nothing to bind here.
        // `kde(data, h, kernel='normal', *, cumulative=False)` (#1830): returns a
        // density (or cumulative) estimator `fn(float64) -> float64`.
        "kde" => {
            expect_arg_types(
                checker,
                "statistics",
                method,
                args,
                2,
                4,
                span,
                |index| match index {
                    1 => Some(&[Ty::Float64, Ty::Float32, Ty::Int64, Ty::UntypedInt]),
                    2 => Some(&[Ty::Str]),
                    3 => Some(&[Ty::Bool]),
                    _ => None,
                },
            );
            if let Some(a) = args.first() {
                check_real_data(checker, method, a);
            }
            Some(fn_ty(vec![Ty::Float64], Ty::Float64))
        }
        // `kde_random(data, h, kernel='normal', *, seed=None)` (#1830): returns a
        // zero-argument sampler `fn() -> float64`.
        "kde_random" => {
            expect_arg_types(
                checker,
                "statistics",
                method,
                args,
                2,
                4,
                span,
                |index| match index {
                    1 => Some(&[Ty::Float64, Ty::Float32, Ty::Int64, Ty::UntypedInt]),
                    2 => Some(&[Ty::Str]),
                    3 => Some(FIXED_INTS),
                    _ => None,
                },
            );
            if let Some(a) = args.first() {
                check_real_data(checker, method, a);
            }
            Some(fn_ty(vec![], Ty::Float64))
        }
        // `median_grouped(data, interval=1.0)` (#1828) -> float64.
        "median_grouped" => {
            expect_arg_types(checker, "statistics", method, args, 1, 2, span, |index| {
                (index == 1).then_some(&[Ty::Float64, Ty::Float32, Ty::Int64, Ty::UntypedInt][..])
            });
            if let Some(a) = args.first() {
                check_real_data(checker, method, a);
            }
            Some(Ty::Float64)
        }
        // Arithmetic means. `mean` keeps the exact numeric type; `fmean` /
        // `geometric_mean` always convert to float. `fmean` / `harmonic_mean`
        // accept an optional equal-length `weights` list (#1828).
        "mean" => {
            expect_argc(checker, "statistics", method, args, 1, span);
            let elem = args
                .first()
                .and_then(|a| numeric_or_exact(checker, method, a));
            Some(exact_result(&elem, checker, method))
        }
        "harmonic_mean" => {
            // `weights` (index 1) is validated as a real list in lowering, so it
            // is left unconstrained here (untyped list literals would otherwise
            // not match a concrete `list[float64]`).
            expect_arg_types(checker, "statistics", method, args, 1, 2, span, |_| None);
            let elem = args
                .first()
                .and_then(|a| numeric_or_exact(checker, method, a));
            // A weighted harmonic mean is always float (its data is real).
            if args.len() >= 2 && !matches!(args[1].value, Expr::None(_)) {
                return Some(Ty::Float64);
            }
            Some(exact_result(&elem, checker, method))
        }
        "fmean" => {
            expect_arg_types(checker, "statistics", method, args, 1, 2, span, |_| None);
            if let Some(a) = args.first() {
                let _ = numeric_or_exact(checker, method, a);
            }
            Some(Ty::Float64)
        }
        "geometric_mean" => {
            expect_argc(checker, "statistics", method, args, 1, span);
            if let Some(a) = args.first() {
                let _ = numeric_or_exact(checker, method, a);
            }
            Some(Ty::Float64)
        }
        // `median` averages the two middle values, so it keeps the exact numeric
        // type (Fraction/Decimal) or returns float64 for real data.
        "median" => {
            expect_argc(checker, "statistics", method, args, 1, span);
            let elem = args
                .first()
                .and_then(|a| numeric_or_exact(checker, method, a));
            Some(exact_result(&elem, checker, method))
        }
        // Selection: `median_low`/`median_high`/`mode` return the element type,
        // `multimode` a list of it. Exact-numeric elements are kept (#1827).
        "mode" | "multimode" | "median_low" | "median_high" => {
            expect_argc(checker, "statistics", method, args, 1, span);
            let elem = args
                .first()
                .and_then(|arg| {
                    let elem = data_element(checker, method, arg)?;
                    if exact_numeric(checker, &elem).is_none()
                        && !(elem.is_signed_int()
                            || matches!(
                                elem,
                                Ty::Bool
                                    | Ty::Char
                                    | Ty::Str
                                    | Ty::Bytes
                                    | Ty::UntypedInt
                                    | Ty::Float64
                                    | Ty::UntypedFloat
                                    | Ty::Unknown
                            ))
                    {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!(
                                "statistics.{method}() does not support elements of type {}",
                                elem.display()
                            ),
                            expr_span(&arg.value),
                        );
                    }
                    Some(elem)
                })
                .unwrap_or(Ty::Unknown);
            let elem = crate::default_type(elem);
            Some(if method == "multimode" {
                Ty::List(Box::new(elem))
            } else {
                elem
            })
        }
        // Spread with an optional centre for real data; exact-numeric data keeps
        // its type (stdev over Fraction yields float64, matching CPython).
        "variance" | "pvariance" | "stdev" | "pstdev" => {
            let mut centres = FIXED_INTS.to_vec();
            centres.extend([
                Ty::Float64,
                Ty::Float32,
                Ty::Optional(Box::new(Ty::Float64)),
            ]);
            let elem = if let Some(a) = args.first() {
                numeric_or_exact(checker, method, a)
            } else {
                None
            };
            // A centre argument is only meaningful for real data.
            expect_arg_types(checker, "statistics", method, args, 1, 2, span, |index| {
                (index == 1).then_some(centres.as_slice())
            });
            if let Some(kind) = elem.as_ref().and_then(|e| exact_numeric(checker, e)) {
                // stdev/pstdev over Fraction round to float64; Decimal keeps Decimal.
                if matches!(method, "stdev" | "pstdev") && kind == "Fraction" {
                    return Some(Ty::Float64);
                }
                return Some(named(kind));
            }
            Some(Ty::Float64)
        }
        // `quantiles(xs[, n][, method])` -> list[float64] (n-1 cut points).
        "quantiles" => {
            expect_arg_types(
                checker,
                "statistics",
                method,
                args,
                1,
                3,
                span,
                |index| match index {
                    1 => Some(FIXED_INTS),
                    2 => Some(&[Ty::Str]),
                    _ => None,
                },
            );
            if let Some(a) = args.first() {
                check_real_data(checker, method, a);
            }
            Some(Ty::List(Box::new(Ty::Float64)))
        }
        // `covariance` / `correlation` over equal-length real lists.
        // `correlation(x, y, *, method='linear')` also accepts 'ranked' (#1828).
        "covariance" => {
            expect_argc(checker, "statistics", method, args, 2, span);
            for a in args.iter().take(2) {
                check_real_data(checker, method, a);
            }
            Some(Ty::Float64)
        }
        "correlation" => {
            expect_arg_types(checker, "statistics", method, args, 2, 3, span, |index| {
                (index == 2).then_some(&[Ty::Str][..])
            });
            for a in args.iter().take(2) {
                check_real_data(checker, method, a);
            }
            Some(Ty::Float64)
        }
        // `linear_regression(xs, ys[, proportional])` -> a LinearRegression result
        // (#1828): `.slope` / `.intercept` and still unpackable as `(slope,
        // intercept)`.
        "linear_regression" => {
            expect_arg_types(checker, "statistics", method, args, 2, 3, span, |index| {
                (index == 2).then_some(&[Ty::Bool])
            });
            for arg in args.iter().take(2) {
                check_real_data(checker, method, arg);
            }
            Some(named("LinearRegression"))
        }
        _ => None,
    }
}

/// The result type of an exact-preserving arithmetic reduction (`mean`,
/// `median`, `harmonic_mean`): the exact numeric type for Fraction/Decimal data,
/// else float64.
fn exact_result(elem: &Option<Ty>, checker: &Checker, _method: &str) -> Ty {
    match elem.as_ref().and_then(|e| exact_numeric(checker, e)) {
        Some(kind) => named(kind),
        None => Ty::Float64,
    }
}
