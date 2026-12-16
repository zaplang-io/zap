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
//! The count is a machine integer and is clamped to the input length.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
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
                | Ty::Named(_, _)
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
            if nt != Ty::Unknown && (!nt.is_int() || nt == Ty::Bigint) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "heap.{method}() count must be a machine integer, found {}",
                        nt.display()
                    ),
                    expr_span(&args[0].value),
                );
            }
            let it = checker.infer(&args[1].value);
            let key = args
                .get(2)
                .map(|arg| &arg.value)
                .filter(|e| !matches!(e, Expr::None(_)));
            let elem = match checker.iterable_elem(&it) {
                Some(elem) => elem,
                None => {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "heap.{method}() expects an iterable, found {}",
                            it.display()
                        ),
                        expr_span(&args[1].value),
                    );
                    Ty::Unknown
                }
            };
            if let Some(expr) = key {
                check_key(checker, method, &elem, expr);
            } else if !is_orderable(&elem) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "heap.{method}() needs an orderable element or a key= selecting an orderable key, found {}",
                        elem.display()
                    ),
                    expr_span(&args[1].value),
                );
            }
            Some(Ty::List(Box::new(elem)))
        }
        "merge" => Some(check_merge(checker, args)),
        _ => None,
    }
}

fn check_merge(checker: &mut Checker, args: &[Arg]) -> Ty {
    let options =
        zapc_syntax::seam_sigs::seam_method_params("heap", "merge").expect("merge signature");
    let mut seen = std::collections::HashSet::new();
    let mut elem = Ty::Unknown;
    let mut key = None;
    for arg in args {
        if arg.spread != zapc_syntax::ast::ArgSpread::None {
            checker.error(
                ErrorCode::ZAP4023,
                "heap.merge() takes explicit positional iterables".to_string(),
                arg.span,
            );
            continue;
        }
        if let Some(name) = arg.name.as_deref() {
            if !options.contains(&name) || !seen.insert(name) {
                checker.error(
                    ErrorCode::ZAP4023,
                    format!("unknown or repeated keyword '{name}' in heap.merge()"),
                    arg.span,
                );
            } else if name == "key" {
                key = Some(&arg.value).filter(|e| !matches!(e, Expr::None(_)));
            } else {
                let ty = checker.infer(&arg.value);
                if !matches!(ty, Ty::Bool | Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        "heap.merge() reverse= must be bool".to_string(),
                        arg.span,
                    );
                }
            }
            continue;
        }
        if !seen.is_empty() {
            checker.error(
                ErrorCode::ZAP4023,
                "positional argument follows keyword argument in heap.merge()".to_string(),
                arg.span,
            );
        }
        let source = checker.infer(&arg.value);
        let Some(item) = checker.iterable_elem(&source).map(crate::default_type) else {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "heap.merge() expects an iterable, found {}",
                    source.display()
                ),
                arg.span,
            );
            continue;
        };
        if elem == Ty::Unknown {
            elem = item;
        } else if item != Ty::Unknown && elem != item {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "heap.merge() inputs must have a common element type, found {} and {}",
                    elem.display(),
                    item.display()
                ),
                arg.span,
            );
        }
    }
    if let Some(key) = key {
        check_key(checker, "merge", &elem, key);
    } else if !is_orderable(&elem) {
        if let Some(arg) = args.iter().find(|a| a.name.is_none()) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "heap.merge() needs an orderable element or key=, found {}",
                    elem.display()
                ),
                arg.span,
            );
        }
    }
    checker.reified_iter_type(&elem)
}

fn check_key(checker: &mut Checker, method: &str, elem: &Ty, expr: &Expr) {
    let span = expr_span(expr);
    let ret = match expr {
        Expr::Lambda { params, body, .. } => {
            let [param] = params.as_slice() else {
                checker.error(
                    ErrorCode::ZAP4021,
                    format!("heap.{method}() key= must take one argument"),
                    span,
                );
                return;
            };
            checker.push_scope();
            checker.declare(param, elem.clone(), span);
            let ret = checker.infer(body);
            checker.pop_scope();
            ret
        }
        Expr::Name(name, _)
            if checker.lookup(name).is_none()
                && !checker.sigs.contains_key(name)
                && matches!(name.as_str(), "len" | "abs") =>
        {
            check_key_call(checker, elem, expr.clone(), span, false)
        }
        Expr::Attr { base, .. } => check_key_call(
            checker,
            elem,
            expr.clone(),
            span,
            matches!(base.as_ref(), Expr::Name(name, _) if name == "str"),
        ),
        _ => {
            let key = checker.infer(expr);
            let Ty::Func(sig) = key else {
                if !matches!(key, Ty::Unknown)
                    || matches!(expr, Expr::Name(name, _) if crate::BUILTINS.contains(&name.as_str()))
                {
                    checker.error(
                        ErrorCode::ZAP4021,
                        format!("heap.{method}() key= must be a unary function, len, abs, or a method reference"),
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
            sig.ret
        }
    };
    if !is_orderable(&ret) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "heap.{method}() key= must return an orderable key, found {}",
                ret.display()
            ),
            span,
        );
    }
}

fn check_key_call(
    checker: &mut Checker,
    elem: &Ty,
    mut callee: Expr,
    span: Span,
    unbound_str: bool,
) -> Ty {
    let name = "$heap_key_value";
    let element = Expr::Name(name.to_string(), span);
    let args = if unbound_str {
        if let Expr::Attr { base, .. } = &mut callee {
            **base = element;
        }
        if !matches!(elem, Ty::Str | Ty::Unknown) {
            checker.error(
                ErrorCode::ZAP4021,
                "str method key= requires str elements".to_string(),
                span,
            );
        }
        vec![]
    } else {
        vec![Arg {
            name: None,
            value: element,
            spread: zapc_syntax::ast::ArgSpread::None,
            span,
        }]
    };
    checker.push_scope();
    checker.declare(name, elem.clone(), span);
    let ret = checker.infer(&Expr::Call {
        callee: Box::new(callee),
        args,
        span,
    });
    checker.pop_scope();
    ret
}
