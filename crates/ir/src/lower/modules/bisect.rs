//! `bisect` module — lowering facet (ticket #102, generalized #983).
//!
//! Emits the element-typed `zap_bisect_*_{i64,ptr,f64}` runtime calls over a
//! sorted `ZapList[T]` handle. The list argument is a `Ptr`; the element kind
//! (read off the list's `Ty::List(elem)`) selects the typed entry point and the
//! runtime comparator (integer / byte-wise `str` / IEEE-float total order),
//! mirroring `heap`'s `_i64` / `_ptr` / `_f64` suffixing. `insort_*` mutate the
//! list in place (no result). Sema has checked the element is `Comparable`.

use zapc_syntax::ast;

use super::support::{call_ret, call_void};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "bisect",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let method = match method {
        "bisect" => "bisect_right",
        "insort" => "insort_right",
        "bisect_left" | "bisect_right" | "insort_left" | "insort_right" => method,
        _ => return Ok(None),
    };
    if !(2..=4).contains(&args.len()) {
        return Err(err(format!(
            "bisect.{method}(a, x, lo=0, hi=None) takes 2 to 4 arguments"
        )));
    }
    let (list_val, list_ty) = lowerer.expr(&args[0].value)?;
    let Ty::List(elem) = list_ty else {
        return Err(err(format!(
            "bisect.{method}() expects a list argument, found {list_ty:?}"
        )));
    };
    // `str` compares byte-wise (a `ptr` word), `f64` by total order, integer
    // widths/`bool`/`char`/enum as plain `i64` words. An **ordered value struct**
    // (one with `@derive(Ord)` or a hand-written `__cmp__`, D-0047) orders by that
    // comparator, matching `< <= > >=`, `sort`/`min`/`max` (#2329), and CPython's
    // `bisect` over comparable objects — the `fn` suffix threads the element
    // `__cmp__` function pointer into the `zap_bisect_*_fn` runtime, exactly how
    // the comparator sort (#2329) and a struct-keyed dict hand their callbacks to
    // the runtime (zaplang-io/zap#2339). Any other aggregate still has no runtime
    // ordering.
    let (suffix, cmpfn) = match elem {
        Elem::I64 | Elem::Bool | Elem::Char | Elem::Enum(_) => ("i64", None),
        Elem::F64 => ("f64", None),
        // `str` and `bytes` are both byte-comparable `ZapStr` words (#1074).
        Elem::Ptr | Elem::Bytes => ("ptr", None),
        Elem::Struct(sid) if lowerer.struct_has_dunder(sid, "__cmp__") => {
            ("fn", Some(lowerer.cmp_fn_addr(sid)))
        }
        Elem::Struct(sid) => {
            // A NAMED value struct without `__cmp__`: point at the fix
            // (`@derive(Ord)` or a hand-written `__cmp__`), not just the generic
            // "not supported". An anonymous aggregate (tuple/view, no `ctx.names`
            // entry) keeps the generic message.
            if let Some(name) = lowerer.ctx.names.get(sid as usize) {
                return Err(err(format!(
                    "bisect cannot order value struct '{name}': add @derive(Ord) \
                     (or define __cmp__); bisect orders by the element's own \
                     ordering (there is no key= on bisect)"
                )));
            }
            return Err(err(
                "bisect over a list of this element type is not supported \
                 (only integers, float64, str, char, or an ordered value struct)",
            ));
        }
        _ => {
            return Err(err(
                "bisect over a list of this element type is not supported \
                 (only integers, float64, str, char, or an ordered value struct)",
            ))
        }
    };
    let (v, vt) = lowerer.expr(&args[1].value)?;
    let v = lowerer.coerce(v, vt, elem.ty());
    // Bounds checks and user comparators can raise into a surrounding try.
    let lo = lower_bound(lowerer, args.get(2), 0)?;
    let hi = lower_bound(lowerer, args.get(3), -1)?;
    let mut cargs = vec![list_val, v, lo, hi];
    if let Some(cmpfn) = cmpfn {
        cargs.push(cmpfn);
    }
    let throwing = true;
    Ok(Some(match method {
        "bisect_left" => call_ret(
            lowerer,
            &format!("zap_bisect_left_{suffix}"),
            cargs,
            Ty::I64,
            throwing,
        ),
        "bisect_right" => call_ret(
            lowerer,
            &format!("zap_bisect_right_{suffix}"),
            cargs,
            Ty::I64,
            throwing,
        ),
        "insort_left" => call_void(
            lowerer,
            &format!("zap_bisect_insort_left_{suffix}"),
            cargs,
            throwing,
        ),
        // insort_right
        _ => call_void(
            lowerer,
            &format!("zap_bisect_insort_right_{suffix}"),
            cargs,
            throwing,
        ),
    }))
}

fn lower_bound(
    lowerer: &mut FnLower,
    arg: Option<&ast::Arg>,
    default: i64,
) -> Result<Value, LowerError> {
    match arg.map(|arg| &arg.value) {
        None | Some(ast::Expr::None(_)) => Ok(lowerer.iconst(Ty::I64, default)),
        Some(expr) => {
            let (value, ty) = lowerer.expr(expr)?;
            Ok(lowerer.coerce(value, ty, Ty::I64))
        }
    }
}
