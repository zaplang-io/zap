//! Type checking for binary search and sorted insertion on sequences.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{assignable, dtype_scalar_ty, expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "bisect",
    check,
};

/// Admit the scalar and lexicographic orders available to bisect.
fn is_bisect_comparable(checker: &Checker, ty: &Ty) -> bool {
    match ty {
        Ty::Unknown => true,
        Ty::Tuple(fields) => fields
            .iter()
            .all(|field| is_bisect_comparable(checker, field)),
        Ty::Named(name) => {
            checker.enums.get(name).is_some_and(|en| !en.is_sum)
                || checker.forward_dunder_ret(ty, "__cmp__", ty) == Some(Ty::Int64)
                || checker.bound_dunder_sig(ty, ty, "__cmp__").is_some()
        }
        _ => checker.primitive_satisfies_capability(ty, "Comparable"),
    }
}

fn sequence_element(checker: &Checker, ty: &Ty, insert: bool) -> Option<Ty> {
    match ty {
        Ty::List(elem) | Ty::Deque(elem) => Some((**elem).clone()),
        Ty::VarTuple(elem) if !insert => Some((**elem).clone()),
        Ty::Tuple(fields) if !insert => fields
            .first()
            .filter(|first| fields.iter().all(|field| field == *first))
            .cloned(),
        Ty::Str if !insert => Some(Ty::Char),
        Ty::Bytes | Ty::ByteArray | Ty::Range if !insert => Some(Ty::Int64),
        Ty::Array(Some(dtype), Some(1)) if !insert => Some(dtype_scalar_ty(*dtype)),
        Ty::Unknown => Some(Ty::Unknown),
        _ => {
            let info = checker.struct_info(ty)?;
            let len = info.methods.get("__len__")?;
            let get = info.methods.get("__getitem__")?;
            if len.params.len() != 1
                || len.ret != Ty::Int64
                || get.params.len() != 2
                || !checker.coercible(&Ty::Int64, &get.params[1].ty)
                || get.ret == Ty::Unit
            {
                return None;
            }
            if insert {
                let put = info.methods.get("insert")?;
                if put.params.len() != 3
                    || !checker.coercible(&Ty::Int64, &put.params[1].ty)
                    || !checker.coercible(&get.ret, &put.params[2].ty)
                {
                    return None;
                }
            }
            Some(get.ret.clone())
        }
    }
}

fn check_sequence_and_value(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    let insert = method.starts_with("insort");
    if !(2..=5).contains(&args.len()) {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "bisect.{method}(a, x, lo=0, hi=None, *, key=None) takes 2 to 5 arguments, found {}",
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
    let Some(elem) = sequence_element(checker, &t, insert) else {
        let expected = if insert {
            "an insertable sequence"
        } else {
            "an indexable sequence with one element type"
        };
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "bisect.{method}() expects {expected}, found {}",
                t.display()
            ),
            expr_span(&args[0].value),
        );
        return;
    };
    let projection = args
        .get(4)
        .filter(|arg| !matches!(arg.value, Expr::None(_)));
    let order_ty = match projection {
        Some(arg) => check_key(checker, method, &arg.value, &elem),
        None => {
            if !is_bisect_comparable(checker, &elem) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "bisect.{method}() needs comparable elements or key=; {} has no ordering (use @derive(Ord) / __cmp__ on a value struct)",
                        elem.display()
                    ),
                    expr_span(&args[0].value),
                );
            }
            elem.clone()
        }
    };
    let expected = if insert { &elem } else { &order_ty };
    if !checker.coercible(&vt, expected) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "bisect.{method}() value has type {}, expected {}",
                vt.display(),
                expected.display()
            ),
            expr_span(&args[1].value),
        );
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // bisect.bisect_left(xs, x) / bisect_right(xs, x) -> int64 (insertion point).
        "bisect_left" | "bisect_right" | "bisect" => {
            check_sequence_and_value(checker, method, args, span);
            Some(Ty::Int64)
        }
        // bisect.insort_left(xs, x) / insort_right(xs, x): insert in place, no result.
        "insort_left" | "insort_right" | "insort" => {
            check_sequence_and_value(checker, method, args, span);
            Some(Ty::Unit)
        }
        _ => None,
    }
}

fn check_key(checker: &mut Checker, method: &str, key: &Expr, elem: &Ty) -> Ty {
    let span = expr_span(key);
    let ret = match key {
        Expr::Lambda { params, body, .. } if params.len() == 1 => {
            checker.push_scope();
            checker.declare_param(&params[0], elem.clone(), span);
            let ret = checker.infer(body);
            checker.pop_scope();
            ret
        }
        Expr::Name(name, _)
            if name == "len"
                && checker.lookup(name).is_none()
                && !checker.sigs.contains_key(name) =>
        {
            Ty::Int64
        }
        _ => match checker.infer(key) {
            Ty::Func(sig)
                if sig.params.len() == 1 && checker.coercible(elem, &sig.params[0].ty) =>
            {
                sig.ret
            }
            other => {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "bisect.{method}() key must be a unary function accepting {}, found {}",
                        elem.display(),
                        other.display()
                    ),
                    span,
                );
                return Ty::Unknown;
            }
        },
    };
    if !is_bisect_comparable(checker, &ret) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "bisect.{method}() key must return an orderable type, found {}",
                ret.display()
            ),
            span,
        );
        Ty::Unknown
    } else {
        ret
    }
}
