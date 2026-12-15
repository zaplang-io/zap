//! `statistics` module — sema facet (#980, D-0243, epic #966).
//!
//! The ergonomic scalar-list descriptive-statistics surface (Python
//! `statistics`). Every function takes a numeric list — `list[float64]` OR
//! `list[int64]` (an integer list is read element-wise and promoted to `float`
//! at the runtime boundary) — and returns `float64`, except `multimode` /
//! `quantiles`, which return `list[float64]`, and `linear_regression`, which
//! returns a `(float64, float64)` tuple `(slope, intercept)`.
//!
//! All results are `float` (D-0243): unlike Python, `median_low`/`median_high`/
//! `mode` return the selected element's `float` value rather than the input
//! type — the module keeps one static return type. Empty / invalid input raises
//! `ValueError` (the StatisticsError-equivalent — Python's `StatisticsError`
//! subclasses `ValueError`). Built on list iteration + `math`, NOT on the
//! numeric-array reductions (#505).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::{expect_arg_types, expect_argc, ModuleCheck};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "statistics",
    check,
};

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

fn check_numeric_data(checker: &mut Checker, method: &str, arg: &Arg) {
    if let Some(elem) = data_element(checker, method, arg) {
        if !(elem.is_signed_int()
            || matches!(
                elem,
                Ty::Bool | Ty::UntypedInt | Ty::Float64 | Ty::UntypedFloat | Ty::Unknown
            ))
        {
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

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // Means + order statistics: one numeric list -> float64.
        "mean" | "fmean" | "geometric_mean" | "harmonic_mean" | "median" => {
            expect_argc(checker, "statistics", method, args, 1, span);
            if let Some(a) = args.first() {
                check_numeric_data(checker, method, a);
            }
            Some(Ty::Float64)
        }
        "mode" | "multimode" | "median_low" | "median_high" => {
            expect_argc(checker, "statistics", method, args, 1, span);
            let elem = args
                .first()
                .and_then(|arg| {
                    let elem = data_element(checker, method, arg)?;
                    if !(elem.is_signed_int()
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
        // Spread with an optional centre: `variance(xs[, xbar])` etc. -> float64.
        "variance" | "pvariance" | "stdev" | "pstdev" => {
            let mut centres = FIXED_INTS.to_vec();
            centres.extend([
                Ty::Float64,
                Ty::Float32,
                Ty::Optional(Box::new(Ty::Float64)),
            ]);
            expect_arg_types(checker, "statistics", method, args, 1, 2, span, |index| {
                (index == 1).then_some(centres.as_slice())
            });
            if let Some(a) = args.first() {
                check_numeric_data(checker, method, a);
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
                check_numeric_data(checker, method, a);
            }
            Some(Ty::List(Box::new(Ty::Float64)))
        }
        // Two-list relationships over equal-length numeric lists.
        "covariance" | "correlation" => {
            expect_argc(checker, "statistics", method, args, 2, span);
            if let Some(a) = args.first() {
                check_numeric_data(checker, method, a);
            }
            if let Some(b) = args.get(1) {
                check_numeric_data(checker, method, b);
            }
            Some(Ty::Float64)
        }
        // `linear_regression(xs, ys[, proportional])` -> (slope, intercept).
        "linear_regression" => {
            expect_arg_types(checker, "statistics", method, args, 2, 3, span, |index| {
                (index == 2).then_some(&[Ty::Bool])
            });
            for arg in args.iter().take(2) {
                check_numeric_data(checker, method, arg);
            }
            Some(Ty::Tuple(vec![Ty::Float64, Ty::Float64]))
        }
        _ => None,
    }
}
