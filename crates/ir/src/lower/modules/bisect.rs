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
    let (seq_val, seq_ty) = lowerer.expr(&args[0].value)?;
    let seq = Sequence {
        value: seq_val,
        ty: seq_ty,
        arg: &args[0],
    };
    let (v, vt) = lowerer.expr(&args[1].value)?;
    let lo = lower_bound(lowerer, args.get(2), 0)?;
    let hi = lower_bound(lowerer, args.get(3), -1)?;
    let element = seq.element(lowerer)?;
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
    if let Ty::List(elem) = seq_ty {
        let ir_comparison = match elem {
            Elem::Enum(id) => enum_comparator(lowerer, id).is_some(),
            Elem::Struct(sid) => lowerer.plain_tuple_fields(sid).is_some(),
            _ => false,
        };
        if key.is_none() && !ir_comparison {
            return lower_list_fast(lowerer, method, seq_val, elem, (v, vt), lo, hi).map(Some);
        }
    }
    lower_search(lowerer, method, &seq, (v, vt), key, lo, hi).map(Some)
}

fn lower_list_fast(
    lowerer: &mut FnLower,
    method: &str,
    list_val: Value,
    elem: Elem,
    (v, vt): (Value, Ty),
    lo: Value,
    hi: Value,
) -> Result<(Value, Ty), LowerError> {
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
    // C stores this argument after the search. A value returned by value may
    // point into this frame, so use the usual collection heap box on insertion.
    let v = if cmpfn.is_some() && method.starts_with("insort") {
        lowerer.box_elem_for_store(v, elem.ty())
    } else {
        v
    };
    // Bounds checks and user comparators can raise into a surrounding try.
    let mut cargs = vec![list_val, v, lo, hi];
    if let Some(cmpfn) = cmpfn {
        cargs.push(cmpfn);
    }
    let throwing = true;
    Ok(match method {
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
    })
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

struct Sequence<'a> {
    value: Value,
    ty: Ty,
    arg: &'a Arg,
}

impl Sequence<'_> {
    fn element(&self, lowerer: &FnLower) -> Result<Ty, LowerError> {
        match self.ty {
            Ty::List(elem) | Ty::Deque(elem) | Ty::VarTuple(elem) => Ok(lowerer.elem_read_ty(elem)),
            Ty::Ptr => Ok(Ty::Char),
            Ty::Bytes | Ty::ByteArray | Ty::Range => Ok(Ty::I64),
            Ty::Array(dtype, 1) => Ok(array_element(dtype)),
            Ty::Struct(sid) => {
                if let Some(fields) = lowerer.plain_tuple_fields(sid) {
                    return fields
                        .first()
                        .copied()
                        .filter(|first| fields.iter().all(|field| field == first))
                        .ok_or_else(|| err("bisect requires a homogeneous tuple"));
                }
                if let Some(name) = lowerer.ctx.names.get(sid as usize) {
                    if let Some((_, result)) = lowerer.sigs.get(&format!("{name}____getitem__")) {
                        return Ok(*result);
                    }
                }
                Err(err("bisect requires a sequence with __getitem__"))
            }
            _ => Err(err(
                "bisect requires an indexable sequence with one element type",
            )),
        }
    }

    fn get(&self, lowerer: &mut FnLower, index: Value) -> Result<(Value, Ty), LowerError> {
        if let Ty::Struct(sid) = self.ty {
            if let Some(fields) = lowerer.plain_tuple_fields(sid) {
                let ty = fields[0];
                let len = lowerer.iconst(Ty::I64, fields.len() as i64);
                call_void(lowerer, "zap_bisect_check_probe", vec![index, len], true);
                let dest = lowerer.entry_alloca(ty);
                let done = lowerer.new_block();
                tuple_probe(
                    lowerer,
                    self.value,
                    sid,
                    ty,
                    index,
                    0..fields.len(),
                    dest,
                    done,
                );
                lowerer.position(done);
                return Ok((lowerer.load(dest, ty), ty));
            }
        }
        let span = self.arg.span;
        let slot = lowerer.entry_alloca(Ty::I64);
        lowerer.store(slot, index);
        let name = format!("$bisect_index{slot}");
        lowerer.declare(&name, slot, Ty::I64);
        let (value, ty) =
            lowerer.lower_index_get(&self.arg.value, &Expr::Name(name, span), span)?;
        if let Ty::Array(dtype, 1) = self.ty {
            let scalar = array_element(dtype);
            return Ok((lowerer.coerce(value, ty, scalar), scalar));
        }
        if let Ty::Deque(elem) = self.ty {
            return Ok(lowerer.narrow_read_elem(value, elem));
        }
        Ok((value, ty))
    }

    fn insert(
        &self,
        lowerer: &mut FnLower,
        i: Value,
        x: Value,
        ty: Ty,
    ) -> Result<(Value, Ty), LowerError> {
        let (name, elem, throwing) = match self.ty {
            Ty::List(elem) => ("list", elem, false),
            Ty::Deque(elem) => ("deque", elem, true),
            Ty::Struct(sid) if lowerer.plain_tuple_fields(sid).is_none() => {
                lowerer.call_dunder(
                    sid,
                    "insert",
                    vec![(self.value, self.ty), (i, Ty::I64), (x, ty)],
                )?;
                return Ok((lowerer.iconst(Ty::I32, 0), Ty::I32));
            }
            _ => return Err(err("bisect.insort requires an insertable sequence")),
        };
        let x = lowerer.coerce(x, ty, elem.ty());
        let x = lowerer.box_elem_for_store(x, elem.ty());
        Ok(call_void(
            lowerer,
            &format!("zap_{name}_insert_{}", elem.val_suffix()),
            vec![self.value, i, x],
            throwing,
        ))
    }
}

fn array_element(dtype: Dtype) -> Ty {
    match dtype {
        Dtype::Bool => Ty::I1,
        Dtype::Uint8 => Ty::U8,
        Dtype::U16 => Ty::U16,
        Dtype::U32 => Ty::U32,
        Dtype::U64 => Ty::U64,
        Dtype::Complex => Ty::Complex,
        _ => dtype.storage_ty(),
    }
}

// A fixed tuple has no dynamic field instruction. Select a field directly from
// the original aggregate using a balanced decision tree.
#[allow(clippy::too_many_arguments)]
fn tuple_probe(
    lowerer: &mut FnLower,
    tuple: Value,
    sid: u32,
    ty: Ty,
    index: Value,
    fields: std::ops::Range<usize>,
    dest: Value,
    done: BlockId,
) {
    if fields.len() == 1 {
        let value = lowerer.field_get(tuple, sid, fields.start as u32, ty);
        lowerer.store(dest, value);
        lowerer.set_term(Term::Br(done));
        return;
    }
    let split = fields.start + fields.len() / 2;
    let midpoint = lowerer.iconst(Ty::I64, split as i64);
    let left = compare(lowerer, CmpPred::Lt, index, midpoint);
    let earlier = lowerer.new_block();
    let later = lowerer.new_block();
    lowerer.set_term(Term::BrIf {
        cond: left,
        then_bb: earlier,
        else_bb: later,
    });
    lowerer.position(earlier);
    tuple_probe(
        lowerer,
        tuple,
        sid,
        ty,
        index,
        fields.start..split,
        dest,
        done,
    );
    lowerer.position(later);
    tuple_probe(
        lowerer,
        tuple,
        sid,
        ty,
        index,
        split..fields.end,
        dest,
        done,
    );
}

fn lower_search(
    lowerer: &mut FnLower,
    method: &str,
    seq: &Sequence<'_>,
    (x, xty): (Value, Ty),
    key: Option<(Value, FnSig)>,
    lo: Value,
    hi: Value,
) -> Result<(Value, Ty), LowerError> {
    let left = method.ends_with("_left");
    let insert = method.starts_with("insort");
    let element = seq.element(lowerer)?;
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
    let (len, _) = lowerer.lower_len(seq.value, seq.ty, seq.arg.span)?;
    call_void(lowerer, "zap_bisect_validate_length", vec![len], true);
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
    let (value, value_ty) = seq.get(lowerer, mid)?;
    let value = match &key {
        Some((f, sig)) => project(lowerer, *f, sig, value, value_ty),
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
        seq.insert(lowerer, lo, x, element)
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
