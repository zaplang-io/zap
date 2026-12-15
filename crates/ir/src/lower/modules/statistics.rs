//! `statistics` module — lowering facet (#980, D-0243, epic #966).
//!
//! Each function lowers to a single backing `zap_stats_*` runtime call over the
//! list handle (a `ptr`) plus an `is_float` `i64` flag (1 when the element words
//! are `f64` bits, 0 when they are `int64` words) so one C kernel serves both a
//! `list[float64]` and a `list[int64]`. Every kernel can raise the
//! StatisticsError-equivalent (`ValueError`) on empty / invalid input, so the
//! calls route through [`FnLower::throwing_call`] (via `call_ret(.., true)`) to
//! stay catchable (the "raising runtime calls need throwing_call" rule);
//! `multimode` can raise if its counting table cannot be allocated.
//!
//! `multimode` / `quantiles` return a freshly-built `list[float64]`;
//! `linear_regression` assembles a `(slope, intercept)` tuple from two component
//! calls (the `math.modf`/`frexp` build pattern).

use zapc_syntax::ast;

use super::support::call_ret;
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, gen_opt_is_none, gen_opt_payload, optional_layout, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "statistics",
    lower,
};

/// Pass lists and frozen tuples through directly. Materialize other iterable
/// kinds once, using the language's normal iteration protocol.
fn data_list(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<(Value, Elem), LowerError> {
    let (value, ty) = lowerer.expr(&arg.value)?;
    match ty {
        Ty::List(elem) | Ty::VarTuple(elem) => Ok((value, elem)),
        Ty::Struct(sid) if lowerer.plain_tuple_fields(sid).is_some() => {
            lowerer.tuple_to_iter_list(value, sid)
        }
        _ => {
            let (list, ty) = lowerer.lower_list_from_iterable_value(value, ty)?;
            let Ty::List(elem) = ty else {
                return Err(err("statistics expects an iterable"));
            };
            Ok((list, elem))
        }
    }
}

fn list_and_flag(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<(Value, Value), LowerError> {
    let (list, elem) = data_list(lowerer, arg)?;
    if !matches!(elem, Elem::I64 | Elem::Bool | Elem::F64) {
        return Err(err("statistics expects an iterable of real numbers"));
    }
    let flag = lowerer.iconst(Ty::I64, i64::from(elem == Elem::F64));
    Ok((list, flag))
}

fn lower_centre(
    lowerer: &mut FnLower,
    arg: Option<&ast::Arg>,
) -> Result<(Value, Value), LowerError> {
    let Some(arg) = arg.filter(|arg| !matches!(arg.value, ast::Expr::None(_))) else {
        return Ok((lowerer.iconst(Ty::I64, 0), lowerer.fconst(Ty::F64, 0.0)));
    };
    let (value, ty) = lowerer.expr(&arg.value)?;
    let Some(layout) = optional_layout(lowerer.ctx, ty) else {
        if !ty.is_float() && (ty == Ty::I1 || ty.int_width().is_none()) {
            return Err(err(
                "statistics centre must be a real number or Optional[float64]",
            ));
        }
        return Ok((
            lowerer.iconst(Ty::I64, 1),
            lowerer.coerce(value, ty, Ty::F64),
        ));
    };

    let is_none = gen_opt_is_none(lowerer, &layout, value);
    let has_centre = lowerer.new_value(Ty::I64);
    let zero = lowerer.iconst(Ty::I64, 0);
    let one = lowerer.iconst(Ty::I64, 1);
    lowerer.emit(Inst::Select {
        dest: has_centre,
        cond: is_none,
        a: zero,
        b: one,
    });
    let centre_slot = lowerer.alloca(Ty::F64);
    let default = lowerer.fconst(Ty::F64, 0.0);
    lowerer.store(centre_slot, default);
    let some_bb = lowerer.new_block();
    let end_bb = lowerer.new_block();
    lowerer.set_term(Term::BrIf {
        cond: is_none,
        then_bb: end_bb,
        else_bb: some_bb,
    });
    lowerer.position(some_bb);
    let centre = gen_opt_payload(lowerer, &layout, value);
    lowerer.store(centre_slot, centre);
    lowerer.set_term(Term::Br(end_bb));
    lowerer.position(end_bb);
    Ok((has_centre, lowerer.load(centre_slot, Ty::F64)))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        // Means + order statistics: `zap_stats_<method>(list, is_float) -> f64`.
        "mean" | "fmean" | "geometric_mean" | "harmonic_mean" | "median" => {
            let arg = args
                .first()
                .ok_or_else(|| err(format!("statistics.{method} missing its list argument")))?;
            let (v, flag) = list_and_flag(lowerer, arg)?;
            Ok(Some(call_ret(
                lowerer,
                &format!("zap_stats_{method}"),
                vec![v, flag],
                Ty::F64,
                true,
            )))
        }
        "mode" | "multimode" | "median_low" | "median_high" => {
            let arg = args
                .first()
                .ok_or_else(|| err(format!("statistics.{method} missing data")))?;
            let (list, elem) = data_list(lowerer, arg)?;
            // Matches the runtime's ZAP_SORT_* tags.
            let kind = lowerer.iconst(
                Ty::I64,
                match elem {
                    Elem::I64 | Elem::Bool | Elem::Char => 0,
                    Elem::Ptr | Elem::Bytes => 1,
                    Elem::F64 => 2,
                    _ => {
                        return Err(err(format!(
                            "statistics.{method} does not support this element type"
                        )))
                    }
                },
            );
            let symbol = format!("zap_stats_{method}");
            if method == "multimode" {
                return Ok(Some(call_ret(
                    lowerer,
                    &symbol,
                    vec![list, kind],
                    Ty::List(elem),
                    true,
                )));
            }
            let (index, _) = call_ret(lowerer, &symbol, vec![list, kind], Ty::I64, true);
            let (value, _) = call_ret(
                lowerer,
                &format!("zap_list_get_{}", elem.val_suffix()),
                vec![list, index],
                lowerer.elem_ty(elem),
                false,
            );
            Ok(Some(lowerer.narrow_read_elem(value, elem)))
        }
        // Spread with an optional centre: `(list, is_float, has_centre, centre)`.
        "variance" | "pvariance" | "stdev" | "pstdev" => {
            let arg = args
                .first()
                .ok_or_else(|| err(format!("statistics.{method} missing its list argument")))?;
            let (v, flag) = list_and_flag(lowerer, arg)?;
            let (has_c, centre) = lower_centre(lowerer, args.get(1))?;
            Ok(Some(call_ret(
                lowerer,
                &format!("zap_stats_{method}"),
                vec![v, flag, has_c, centre],
                Ty::F64,
                true,
            )))
        }
        // `quantiles(xs[, n][, method])` -> list[float64].
        "quantiles" => {
            let arg = args
                .first()
                .ok_or_else(|| err("statistics.quantiles missing its list argument"))?;
            let (v, flag) = list_and_flag(lowerer, arg)?;
            let nq = match args.get(1) {
                Some(a) => {
                    let (nv, nt) = lowerer.expr(&a.value)?;
                    if nt == Ty::U64 {
                        call_ret(
                            lowerer,
                            "zap_math_checked_u64_as_i64",
                            vec![nv],
                            Ty::I64,
                            true,
                        )
                        .0
                    } else {
                        lowerer.coerce(nv, nt, Ty::I64)
                    }
                }
                None => lowerer.iconst(Ty::I64, 4),
            };
            let method_v = match args.get(2) {
                Some(a) => lowerer.expr(&a.value)?.0,
                None => {
                    let d = lowerer.new_value(Ty::Ptr);
                    lowerer.emit(Inst::StrConst {
                        dest: d,
                        bytes: b"exclusive".to_vec(),
                    });
                    d
                }
            };
            Ok(Some(call_ret(
                lowerer,
                "zap_stats_quantiles",
                vec![v, flag, nq, method_v],
                Ty::List(Elem::F64),
                true,
            )))
        }
        // Two-list relationships: `(x, fx, y, fy) -> f64`.
        "covariance" | "correlation" => {
            let (vx, fx) = list_and_flag(
                lowerer,
                args.first()
                    .ok_or_else(|| err(format!("statistics.{method} missing its x argument")))?,
            )?;
            let (vy, fy) = list_and_flag(
                lowerer,
                args.get(1)
                    .ok_or_else(|| err(format!("statistics.{method} missing its y argument")))?,
            )?;
            Ok(Some(call_ret(
                lowerer,
                &format!("zap_stats_{method}"),
                vec![vx, fx, vy, fy],
                Ty::F64,
                true,
            )))
        }
        // `linear_regression(xs, ys[, proportional])` -> (slope, intercept).
        "linear_regression" => {
            let (vx, fx) = list_and_flag(
                lowerer,
                args.first()
                    .ok_or_else(|| err("statistics.linear_regression missing its x argument"))?,
            )?;
            let (vy, fy) = list_and_flag(
                lowerer,
                args.get(1)
                    .ok_or_else(|| err("statistics.linear_regression missing its y argument"))?,
            )?;
            let prop = match args.get(2) {
                Some(a) => {
                    let (pv, pt) = lowerer.expr(&a.value)?;
                    lowerer.coerce(pv, pt, Ty::I64)
                }
                None => lowerer.iconst(Ty::I64, 0),
            };
            let slope = lowerer.new_value(Ty::F64);
            lowerer.throwing_call(
                Some(slope),
                "zap_stats_linreg_slope",
                vec![vx, fx, vy, fy, prop],
            );
            let intercept = lowerer.new_value(Ty::F64);
            lowerer.throwing_call(
                Some(intercept),
                "zap_stats_linreg_intercept",
                vec![vx, fx, vy, fy, prop],
            );
            Ok(Some(build_pair(
                lowerer,
                slope,
                Ty::F64,
                intercept,
                Ty::F64,
            )))
        }
        _ => Ok(None),
    }
}

/// Assemble a two-field tuple value `(a: at, b: bt)` — the interned-tuple struct
/// shape a sema `Ty::Tuple` lowers to (mirrors `math`'s `build_pair`).
fn build_pair(lowerer: &mut FnLower, a: Value, at: Ty, b: Value, bt: Ty) -> (Value, Ty) {
    let sid = lowerer.ctx.tuples.borrow_mut().intern(vec![at, bt]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: a,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 1,
        val: b,
    });
    (dest, Ty::Struct(sid))
}
