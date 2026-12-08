//! Lower binary search and sorted insertion.

use zapc_syntax::ast;
use zapc_syntax::span::Span;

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
    let (v, vt) = lowerer.expr(&args[1].value)?;
    let lo = lower_bound(lowerer, args.get(2), 0)?;
    let hi = lower_bound(lowerer, args.get(3), -1)?;
    let comparison = match elem {
        Elem::Enum(id) => enum_comparator(lowerer, id),
        _ => None,
    };
    if comparison.is_some()
        || matches!(elem, Elem::Struct(sid) if lowerer.plain_tuple_fields(sid).is_some())
    {
        return lower_list_search(
            lowerer,
            method,
            list_val,
            elem,
            (v, vt),
            lo,
            hi,
            args[0].span,
        )
        .map(Some);
    }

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
    let v = lowerer.coerce(v, vt, elem.ty());
    // Bounds checks and user comparators can raise into a surrounding try.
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

fn enum_comparator(lowerer: &FnLower, id: u32) -> Option<String> {
    let en = lowerer
        .ctx
        .enums
        .values()
        .find(|en| !en.is_sum && en.enum_id == id)?;
    let symbol = format!("{}____cmp__", en.enum_name);
    lowerer.sigs.contains_key(&symbol).then_some(symbol)
}

/// Tuple and enum comparisons use typed operations rather than decoding words
/// in C. Keeping the probe in ZIR also keeps aggregates visible to the GC.
#[allow(clippy::too_many_arguments)]
fn lower_list_search(
    lowerer: &mut FnLower,
    method: &str,
    list: Value,
    elem: Elem,
    (x, xty): (Value, Ty),
    lo: Value,
    hi: Value,
    span: Span,
) -> Result<(Value, Ty), LowerError> {
    let left = method.ends_with("_left");
    let element = match elem {
        Elem::Bool => Ty::I1,
        Elem::Char => Ty::Char,
        _ => lowerer.elem_ty(elem),
    };
    if !lowerer.arg_repr_compatible(xty, element) {
        return Err(err(format!(
            "bisect.{method}() value does not match the sequence element type"
        )));
    }
    let x = lowerer.coerce(x, xty, element);
    call_void(lowerer, "zap_bisect_validate_lo", vec![lo], true);

    let low_slot = lowerer.entry_alloca(Ty::I64);
    let high_slot = lowerer.entry_alloca(Ty::I64);
    lowerer.store(low_slot, lo);
    lowerer.store(high_slot, hi);
    let length = lowerer.new_block();
    let test = lowerer.new_block();
    let probe = lowerer.new_block();
    let move_low = lowerer.new_block();
    let move_high = lowerer.new_block();
    let done = lowerer.new_block();
    let minus_one = lowerer.iconst(Ty::I64, -1);
    let omitted = compare(lowerer, CmpPred::Eq, hi, minus_one);
    lowerer.set_term(Term::BrIf {
        cond: omitted,
        then_bb: length,
        else_bb: test,
    });

    lowerer.position(length);
    let (len, _) = call_ret(lowerer, "zap_list_len", vec![list], Ty::I64, false);
    lowerer.store(high_slot, len);
    lowerer.set_term(Term::Br(test));

    lowerer.position(test);
    let lo = lowerer.load(low_slot, Ty::I64);
    let hi = lowerer.load(high_slot, Ty::I64);
    let active = compare(lowerer, CmpPred::Lt, lo, hi);
    lowerer.set_term(Term::BrIf {
        cond: active,
        then_bb: probe,
        else_bb: done,
    });

    lowerer.position(probe);
    // lo is non-negative and hi > lo, so neither subtraction nor addition can overflow.
    let width = arithmetic(lowerer, BinOp::Sub, hi, lo);
    let two = lowerer.iconst(Ty::I64, 2);
    let half = arithmetic(lowerer, BinOp::Div, width, two);
    let mid = arithmetic(lowerer, BinOp::Add, lo, half);
    lowerer.emit_race_elem(list, mid, "list element", false, span);
    let (value, _) = call_ret(
        lowerer,
        &format!("zap_list_get_{}", elem.val_suffix()),
        vec![list, mid],
        lowerer.elem_ty(elem),
        true,
    );
    let (value, _) = lowerer.narrow_read_elem(value, elem);
    let (a, b) = if left { (value, x) } else { (x, value) };
    let less = ordered_less(lowerer, a, b, element)?;
    let (then_bb, else_bb) = if left {
        (move_low, move_high)
    } else {
        (move_high, move_low)
    };
    lowerer.set_term(Term::BrIf {
        cond: less,
        then_bb,
        else_bb,
    });

    lowerer.position(move_low);
    let one = lowerer.iconst(Ty::I64, 1);
    let next = arithmetic(lowerer, BinOp::Add, mid, one);
    lowerer.store(low_slot, next);
    lowerer.set_term(Term::Br(test));

    lowerer.position(move_high);
    lowerer.store(high_slot, mid);
    lowerer.set_term(Term::Br(test));

    lowerer.position(done);
    if method.starts_with("insort") {
        let x = lowerer.coerce(x, element, elem.ty());
        let x = lowerer.box_elem_for_store(x, elem.ty());
        Ok(call_void(
            lowerer,
            &format!("zap_list_insert_{}", elem.val_suffix()),
            vec![list, lo, x],
            false,
        ))
    } else {
        Ok((lo, Ty::I64))
    }
}

fn ordered_less(lowerer: &mut FnLower, a: Value, b: Value, ty: Ty) -> Result<Value, LowerError> {
    if let Ty::Enum(id) = ty {
        if let Some(symbol) = enum_comparator(lowerer, id) {
            let cmp = lowerer.new_value(Ty::I64);
            lowerer.throwing_call(Some(cmp), &symbol, vec![a, b]);
            let zero = lowerer.iconst(Ty::I64, 0);
            return Ok(compare(lowerer, CmpPred::Lt, cmp, zero));
        }
    }
    lowerer
        .binop(ast::BinOp::Lt, a, ty, b, ty)
        .map(|(bit, _)| bit)
}

fn arithmetic(lowerer: &mut FnLower, op: BinOp, lhs: Value, rhs: Value) -> Value {
    let dest = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Bin { dest, op, lhs, rhs });
    dest
}

fn compare(lowerer: &mut FnLower, pred: CmpPred, lhs: Value, rhs: Value) -> Value {
    let dest = lowerer.new_value(Ty::I1);
    lowerer.emit(Inst::ICmp {
        dest,
        pred,
        lhs,
        rhs,
    });
    dest
}
