//! `bisect` module — sema facet (ticket #102, generalized #983).
//!
//! Binary search and sorted insertion over an existing sorted `list[T]` (Python
//! `bisect`). `bisect_left`/`bisect_right` return the insertion point;
//! `insort_left`/`insort_right` insert in place keeping the list sorted. The
//! list argument must be a `list[T]` whose element type `T` is `Comparable`
//! (integer, float64, str, or char — the orderable primitives the runtime
//! compares); the value argument must be assignable to `T`. The caller is
//! responsible for the list being sorted.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{assignable, expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "bisect",
    check,
};

/// Whether `t` is an element type `bisect` can order at runtime (the orderable
/// primitives: any integer width, `float64`, `str`, `char`). `Unknown` is
/// permissive so inference gaps do not cascade.
fn is_bisect_comparable(t: &Ty) -> bool {
    t.is_int()
        || matches!(
            t,
            Ty::Float64 | Ty::UntypedFloat | Ty::Str | Ty::Char | Ty::Unknown
        )
}

/// Check the shared `(xs: list[T], x: T)` signature: arg0 is a `list` whose
/// element is `Comparable`, arg1 a value assignable to that element. Both
/// argument expressions are inferred so they are still checked.
fn check_list_and_value(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    if !(2..=4).contains(&args.len()) {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "bisect.{method}(a, x, lo=0, hi=None) takes 2 to 4 arguments, found {}",
                args.len()
            ),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return;
    }
    for (arg, name) in args.iter().skip(2).zip(["lo", "hi"]) {
        if name == "hi" && matches!(arg.value, zapc_syntax::ast::Expr::None(_)) {
            continue;
        }
        let ty = checker.infer(&arg.value);
        if !assignable(&ty, &Ty::Int64) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "bisect.{method}() {name} must be an int64, found {}",
                    ty.display()
                ),
                expr_span(&arg.value),
            );
        }
    }
    let t = checker.infer(&args[0].value);
    let vt = checker.infer(&args[1].value);
    match &t {
        Ty::List(elem) => {
            // An ordered value struct — one that provides `__cmp__` via
            // `@derive(Ord)` or hand-written (D-0047) — is ordered by that
            // `__cmp__`, matching the `< <= > >=` operators and `sort`/`min`/`max`
            // (#2329), using the same `lookup_dunder` the operators use
            // (zaplang-io/zap#2339). Only an element that is neither an orderable
            // scalar nor `__cmp__`-comparable is rejected.
            if !is_bisect_comparable(elem) && checker.lookup_dunder(elem, "__cmp__").is_none() {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "bisect.{method}() needs a list of a comparable element \
                         (integer, float64, str, char, or a value struct with \
                         @derive(Ord) / __cmp__), found list[{}]",
                        elem.display()
                    ),
                    expr_span(&args[0].value),
                );
            } else if !assignable(&vt, elem) && !matches!(vt, Ty::Unknown) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "bisect.{method}() value has type {} but the list holds {}",
                        vt.display(),
                        elem.display()
                    ),
                    expr_span(&args[1].value),
                );
            }
        }
        Ty::Unknown => {}
        _ => checker.error(
            ErrorCode::ZAP4024,
            format!(
                "bisect.{method}() expects a list argument, found {}",
                t.display()
            ),
            expr_span(&args[0].value),
        ),
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // bisect.bisect_left(xs, x) / bisect_right(xs, x) -> int64 (insertion point).
        "bisect_left" | "bisect_right" | "bisect" => {
            check_list_and_value(checker, method, args, span);
            Some(Ty::Int64)
        }
        // bisect.insort_left(xs, x) / insort_right(xs, x): insert in place, no result.
        "insort_left" | "insort_right" | "insort" => {
            check_list_and_value(checker, method, args, span);
            Some(Ty::Unit)
        }
        _ => None,
    }
}
