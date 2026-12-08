//! Lower binary search and sorted insertion.

use zapc_syntax::ast::{self, Arg, Expr};
use zapc_syntax::span::Span;

use super::support::{call_ret, call_void};
use super::{reorder_seam_args, ModuleLower};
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
    let Some(params) = zapc_syntax::seam_sigs::seam_method_params("bisect", method) else {
        return Ok(None);
    };
    let mut materialized = Vec::with_capacity(args.len());
    let mut captures = None;
    for arg in args {
        if arg.name.as_deref() == Some("key") {
            let expr = match &arg.value {
                Expr::Name(name, span)
                    if name == "len"
                        && lowerer.lookup(name).is_none()
                        && !lowerer.sigs.contains_key(name) =>
                {
                    len_lambda(*span)
                }
                expr => expr.clone(),
            };
            if let Expr::Lambda { params, body, .. } = &expr {
                captures = Some(lowerer.capture_lambda(params, body));
                materialized.push(Arg {
                    value: expr,
                    ..arg.clone()
                });
                continue;
            }
        }
        materialized.extend(lowerer.materialize_seam_args(std::slice::from_ref(arg), None)?);
    }
    let args = reorder_seam_args("bisect", method, params, &materialized);
    let method = match method {
        "bisect" => "bisect_right",
        "insort" => "insort_right",
        "bisect_left" | "bisect_right" | "insort_left" | "insort_right" => method,
        _ => return Ok(None),
    };
    if !(2..=5).contains(&args.len()) {
        return Err(err(format!(
            "bisect.{method}(a, x, lo=0, hi=None, *, key=None) takes 2 to 5 arguments"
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
    let element = lowerer.elem_read_ty(elem);
    let key = match args.get(4).map(|arg| &arg.value) {
        None | Some(Expr::None(_)) => None,
        Some(expr) => {
            let (value, ty) = if let Expr::Lambda { params, body, .. } = expr {
                if params.len() != 1 {
                    return Err(err("bisect key must be a unary function"));
                }
                let captures = captures.ok_or_else(|| err("bisect key is keyword-only"))?;
                lowerer.finish_lambda(params, body, &[element], None, captures)?
            } else {
                lowerer.expr(expr)?
            };
            let Ty::Func(signature) = ty else {
                return Err(err("bisect key must be a unary function"));
            };
            let sig = lowerer.ctx.fn_sigs.borrow().get(signature).clone();
            if sig.params.len() != 1 || !lowerer.arg_repr_compatible(element, sig.params[0]) {
                return Err(err(format!(
                    "bisect key must take one {} argument",
                    lowerer.render_ty(&element)
                )));
            }
            Some((value, sig))
        }
    };
    let comparison = match elem {
        Elem::Enum(id) => enum_comparator(lowerer, id),
        _ => None,
    };
    if key.is_some()
        || comparison.is_some()
        || matches!(elem, Elem::Struct(sid) if lowerer.plain_tuple_fields(sid).is_some())
    {
        return lower_list_search(
            lowerer,
            method,
            list_val,
            elem,
            (v, vt),
            key,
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
                     ordering, or pass key="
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
    key: Option<(Value, FnSig)>,
    lo: Value,
    hi: Value,
    span: Span,
) -> Result<(Value, Ty), LowerError> {
    let left = method.ends_with("_left");
    let insert = method.starts_with("insort");
    let element = lowerer.elem_read_ty(elem);
    let order = key.as_ref().map_or(element, |(_, sig)| sig.ret);
    let target = if insert { element } else { order };
    if !lowerer.arg_repr_compatible(xty, target) {
        return Err(err(format!(
            "bisect.{method}() value has type {}, expected {}",
            lowerer.render_ty(&xty),
            lowerer.render_ty(&target)
        )));
    }
    let x = lowerer.coerce(x, xty, target);
    call_void(lowerer, "zap_bisect_validate_lo", vec![lo], true);
    let needle = match (&key, insert) {
        (Some((f, sig)), true) => project(lowerer, *f, sig, x, element),
        _ => x,
    };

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
    let value = match &key {
        Some((f, sig)) => project(lowerer, *f, sig, value, element),
        None => value,
    };
    let (a, b) = if left {
        (value, needle)
    } else {
        (needle, value)
    };
    let less = ordered_less(lowerer, a, b, order)?;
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
    if insert {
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

fn len_lambda(span: Span) -> Expr {
    let name = "$bisect_element".to_string();
    Expr::Lambda {
        params: vec![name.clone()],
        body: Box::new(Expr::Call {
            callee: Box::new(Expr::Name("len".into(), span)),
            args: vec![Arg {
                name: None,
                value: Expr::Name(name, span),
                spread: ast::ArgSpread::None,
                span,
            }],
            span,
        }),
        span,
    }
}

fn project(lowerer: &mut FnLower, f: Value, sig: &FnSig, value: Value, ty: Ty) -> Value {
    let value = lowerer.coerce(value, ty, sig.params[0]);
    let dest = lowerer.new_value(sig.ret);
    let unwind = lowerer.landing_pads.last().copied();
    if let Some(lp) = unwind {
        lowerer.used_lps.insert(lp);
    }
    lowerer.emit(Inst::CallClosure {
        dest: Some(dest),
        callee: f,
        args: vec![value],
        params: sig.params.clone(),
        ret: sig.ret,
        unwind,
    });
    dest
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
    if matches!(ty, Ty::F32 | Ty::F64) {
        let a = lowerer.coerce(a, ty, Ty::F64);
        let b = lowerer.coerce(b, ty, Ty::F64);
        let (cmp, _) = call_ret(lowerer, "zap_bisect_float_cmp", vec![a, b], Ty::I64, false);
        let zero = lowerer.iconst(Ty::I64, 0);
        return Ok(compare(lowerer, CmpPred::Lt, cmp, zero));
    }
    if ty == Ty::I1 {
        let a = lowerer.coerce(a, ty, Ty::I64);
        let b = lowerer.coerce(b, ty, Ty::I64);
        return Ok(compare(lowerer, CmpPred::Lt, a, b));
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
