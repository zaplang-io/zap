//! `heap` module — sema facet (ticket #978, D-0236).
//!
//! The `heap[T]` *type* (construction, O(n) heapify via `heap[T](xs)`, and the
//! `push`/`pop`/`peek`/`replace`/`pushpop` methods) is checked in `lib.rs`. This
//! file hosts only the two free FUNCTIONS that take an iterable and return a
//! fresh `list[T]`, mirroring Python's `heapq.nlargest` / `heapq.nsmallest`:
//!
//! ```text
//!     heap.nlargest(n, xs)            # the n largest, descending
//!     heap.nsmallest(n, xs)          # the n smallest, ascending
//!     heap.nlargest(n, xs, key=f)    # ordered by f(x), a fn(T) -> K selector
//! ```
//!
//! Both return `list[T]` (the element type of the iterable). Without `key=`, the
//! element type must itself be orderable at runtime; with `key=`, the element
//! type is unconstrained and the key's result type carries the ordering.
//! The count is a signed machine integer and is clamped to the input length.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "heap",
    check,
};

/// Whether `t` is an element type the heap can order directly (no `key=`): any
/// integer width, `float64`, `str`, `char`, `bool`, or a named type (an enum is
/// ordered by its tier-1 discriminant; a non-orderable named type such as a
/// struct is rejected by the lowering with the exact kind). `Unknown` is
/// permissive so inference gaps do not cascade into spurious errors.
pub(crate) fn is_orderable(t: &Ty) -> bool {
    matches!(t, Ty::Tuple(fields) if fields.iter().all(is_orderable))
        || t.is_signed_int()
        || matches!(
            t,
            Ty::Float64
                | Ty::UntypedFloat
                | Ty::UntypedInt
                | Ty::Str
                | Ty::Bytes
                | Ty::Char
                | Ty::Bool
                | Ty::Named(_)
                | Ty::Unknown
        )
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // heap.nlargest(n, xs[, key]) / heap.nsmallest(n, xs[, key]) -> list[T].
        "nlargest" | "nsmallest" => {
            if args.len() < 2 || args.len() > 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "heap.{method}(n, iterable, key=...) takes 2 arguments plus \
                         an optional key, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
                return Some(Ty::List(Box::new(Ty::Unknown)));
            }
            let nt = checker.infer(&args[0].value);
            if !nt.is_signed_int() && !matches!(nt, Ty::UntypedInt | Ty::Unknown) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "heap.{method}() count must be a signed machine integer, found {}",
                        nt.display()
                    ),
                    expr_span(&args[0].value),
                );
            }
            let it = checker.infer(&args[1].value);
            let key = args
                .get(2)
                .map(|arg| (&arg.value, checker.infer(&arg.value)));
            match &it {
                Ty::List(elem) => {
                    if let Some((expr, kt)) = &key {
                        check_key_signature(checker, method, expr_span(expr), elem, kt);
                    }
                    if key.is_none() && !is_orderable(elem) {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!(
                                "heap.{method}() needs a list of an orderable element \
                                 (integer, bool, char, enum, float64, str, or bytes), or a \
                                 key= selecting an orderable key, found list[{}]",
                                elem.display()
                            ),
                            expr_span(&args[1].value),
                        );
                    }
                    Some(Ty::List(elem.clone()))
                }
                Ty::Unknown => Some(Ty::List(Box::new(Ty::Unknown))),
                _ => {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "heap.{method}() expects a list as its iterable argument, \
                             found {}",
                            it.display()
                        ),
                        expr_span(&args[1].value),
                    );
                    Some(Ty::List(Box::new(Ty::Unknown)))
                }
            }
        }
        _ => None,
    }
}

fn check_key_signature(checker: &mut Checker, method: &str, span: Span, elem: &Ty, key: &Ty) {
    let Ty::Func(sig) = key else {
        if !matches!(key, Ty::Unknown) {
            checker.error(
                ErrorCode::ZAP4021,
                format!(
                    "heap.{method}() key= must be a function, found {}",
                    key.display()
                ),
                span,
            );
        }
        return;
    };
    let [param] = sig.params.as_slice() else {
        checker.error(
            ErrorCode::ZAP4021,
            format!("heap.{method}() key= must take one argument"),
            span,
        );
        return;
    };
    if param.variadic || param.kwargs || param.keyword_only {
        checker.error(
            ErrorCode::ZAP4021,
            format!("heap.{method}() key= must take one argument positionally"),
            span,
        );
    } else if !checker.coercible(elem, &param.ty) {
        checker.error(
            ErrorCode::ZAP4021,
            format!(
                "heap.{method}() key= must accept element type {}, found {}",
                elem.display(),
                param.ty.display()
            ),
            span,
        );
    }
}
