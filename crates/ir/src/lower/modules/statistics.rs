//! Lower statistics over the normal iteration protocol to list-based kernels.
//! Scalar selections get an index from the kernel and use the typed list
//! getter. All kernels route through throwing_call for catchable errors.
//! Fraction/Decimal inputs (#1827), NormalDist / kde / kde_random (#1829/#1830)
//! and the weighted / grouped / ranked APIs (#1828) dispatch to the pure-Zap
//! `__stats_*` prelude (`crates/syntax/src/stats_prelude.zap`).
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
    let flag = real_flag(lowerer, elem)?;
    Ok((list, flag))
}

/// The int-vs-float word flag for an already-materialized real list, rejecting a
/// non-real element kind. Used after `data_list` so the data is evaluated once.
fn real_flag(lowerer: &mut FnLower, elem: Elem) -> Result<Value, LowerError> {
    if !matches!(elem, Elem::I64 | Elem::Bool | Elem::F64) {
        return Err(err("statistics expects an iterable of real numbers"));
    }
    Ok(lowerer.iconst(Ty::I64, i64::from(elem == Elem::F64)))
}

/// The prelude struct id for a statistics value type (`NormalDist` /
/// `LinearRegression`), analogous to `fraction_sid`.
fn prelude_sid(lowerer: &FnLower, name: &str) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get(name)
        .copied()
        .filter(|id| lowerer.ctx.prelude_ids.contains(id))
        .ok_or_else(|| {
            err(format!(
                "{name} struct unavailable (statistics prelude missing)"
            ))
        })
}

/// When a statistics list's element is a `Fraction` / `Decimal` value type,
/// the `("frac"|"dec", struct sid)` used to dispatch to the exact helpers.
fn exact_elem(lowerer: &FnLower, elem: Elem) -> Option<(&'static str, u32)> {
    let ty = lowerer.elem_ty(elem);
    if let Some(sid) = lowerer.fraction_receiver(ty) {
        return Some(("frac", sid));
    }
    if let Some(sid) = lowerer.decimal_receiver(ty) {
        return Some(("dec", sid));
    }
    None
}

/// Widen a numeric (int/float) list value to `list[float64]`.
fn widen_numeric(lowerer: &mut FnLower, list: Value, flag: Value) -> Value {
    call_ret(
        lowerer,
        "zap_stats_f64_list",
        vec![list, flag],
        Ty::List(Elem::F64),
        false,
    )
    .0
}

/// Materialize any supported statistics input (real, Fraction or Decimal) as a
/// `list[float64]` for the float-domain pure-Zap helpers.
fn to_f64_list(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<Value, LowerError> {
    let (v, elem) = data_list(lowerer, arg)?;
    if let Some((kind, _)) = exact_elem(lowerer, elem) {
        let func = if kind == "frac" {
            "__stats_floats_frac"
        } else {
            "__stats_floats_dec"
        };
        return Ok(call_ret(lowerer, func, vec![v], Ty::List(Elem::F64), false).0);
    }
    if !matches!(elem, Elem::I64 | Elem::Bool | Elem::F64) {
        return Err(err("statistics expects an iterable of real numbers"));
    }
    let flag = lowerer.iconst(Ty::I64, i64::from(elem == Elem::F64));
    Ok(widen_numeric(lowerer, v, flag))
}

/// Lower an argument that must be a `float64`, coercing from any numeric type.
fn f64_arg(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<Value, LowerError> {
    let (v, ty) = lowerer.expr(&arg.value)?;
    Ok(lowerer.coerce(v, ty, Ty::F64))
}

/// A `str` constant value (for a defaulted kernel / method name).
fn str_const(lowerer: &mut FnLower, text: &[u8]) -> Value {
    let d = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest: d,
        bytes: text.to_vec(),
    });
    d
}

fn lower_centre(
    lowerer: &mut FnLower,
    arg: Option<&ast::Arg>,
) -> Result<(Value, Value, Value), LowerError> {
    let unused_word = lowerer.iconst(Ty::I64, 0);
    let Some(arg) = arg.filter(|arg| !matches!(arg.value, ast::Expr::None(_))) else {
        return Ok((unused_word, lowerer.fconst(Ty::F64, 0.0), unused_word));
    };
    let (value, ty) = lowerer.expr(&arg.value)?;
    let Some(layout) = optional_layout(lowerer.ctx, ty) else {
        if !ty.is_float() && (ty == Ty::I1 || ty.int_width().is_none()) {
            return Err(err(
                "statistics centre must be a real number or Optional[float64]",
            ));
        }
        if ty.is_float() {
            return Ok((
                lowerer.iconst(Ty::I64, 1),
                lowerer.coerce(value, ty, Ty::F64),
                unused_word,
            ));
        }
        let kind = if ty.is_unsigned() { 3 } else { 2 };
        return Ok((
            lowerer.iconst(Ty::I64, kind),
            lowerer.fconst(Ty::F64, 0.0),
            lowerer.coerce(value, ty, Ty::I64),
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
    Ok((has_centre, lowerer.load(centre_slot, Ty::F64), unused_word))
}

/// The sort-kind tag for a selection kernel over a real element.
fn sort_kind(lowerer: &mut FnLower, method: &str, elem: Elem) -> Result<Value, LowerError> {
    Ok(lowerer.iconst(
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
    ))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        // NormalDist(mu=0.0, sigma=1.0) (#1829).
        "NormalDist" => {
            let mu = match args.first() {
                Some(a) => f64_arg(lowerer, a)?,
                None => lowerer.fconst(Ty::F64, 0.0),
            };
            let sigma = match args.get(1) {
                Some(a) => f64_arg(lowerer, a)?,
                None => lowerer.fconst(Ty::F64, 1.0),
            };
            let sid = prelude_sid(lowerer, "NormalDist")?;
            Ok(Some(call_ret(
                lowerer,
                "__stats_normaldist",
                vec![mu, sigma],
                Ty::Struct(sid),
                true,
            )))
        }
        // kde(data, h, kernel='normal', *, cumulative=False) (#1830).
        "kde" => {
            let data = to_f64_list(
                lowerer,
                args.first()
                    .ok_or_else(|| err("statistics.kde missing data"))?,
            )?;
            let h = f64_arg(
                lowerer,
                args.get(1)
                    .ok_or_else(|| err("statistics.kde missing bandwidth h"))?,
            )?;
            let kernel = match args.get(2) {
                Some(a) => lowerer.expr(&a.value)?.0,
                None => str_const(lowerer, b"normal"),
            };
            let cumulative = match args.get(3) {
                Some(a) => {
                    let (v, ty) = lowerer.expr(&a.value)?;
                    lowerer.coerce(v, ty, Ty::I1)
                }
                None => lowerer.iconst(Ty::I1, 0),
            };
            let sig = lowerer
                .ctx
                .fn_sigs
                .borrow_mut()
                .intern(vec![Ty::F64], Ty::F64);
            Ok(Some(call_ret(
                lowerer,
                "__stats_kde",
                vec![data, h, kernel, cumulative],
                Ty::Func(sig),
                true,
            )))
        }
        // kde_random(data, h, kernel='normal', *, seed=None) (#1830).
        "kde_random" => {
            let data = to_f64_list(
                lowerer,
                args.first()
                    .ok_or_else(|| err("statistics.kde_random missing data"))?,
            )?;
            let h = f64_arg(
                lowerer,
                args.get(1)
                    .ok_or_else(|| err("statistics.kde_random missing bandwidth h"))?,
            )?;
            let kernel = match args.get(2) {
                Some(a) => lowerer.expr(&a.value)?.0,
                None => str_const(lowerer, b"normal"),
            };
            let (seed, seeded) = match args
                .get(3)
                .filter(|a| !matches!(a.value, ast::Expr::None(_)))
            {
                Some(a) => {
                    let (v, ty) = lowerer.expr(&a.value)?;
                    (lowerer.coerce(v, ty, Ty::I64), lowerer.iconst(Ty::I1, 1))
                }
                None => (lowerer.iconst(Ty::I64, 0), lowerer.iconst(Ty::I1, 0)),
            };
            let sig = lowerer.ctx.fn_sigs.borrow_mut().intern(vec![], Ty::F64);
            Ok(Some(call_ret(
                lowerer,
                "__stats_kde_random",
                vec![data, h, kernel, seed, seeded],
                Ty::Func(sig),
                true,
            )))
        }
        // median_grouped(data, interval=1.0) (#1828).
        "median_grouped" => {
            let data = to_f64_list(
                lowerer,
                args.first()
                    .ok_or_else(|| err("statistics.median_grouped missing data"))?,
            )?;
            let interval = match args.get(1) {
                Some(a) => f64_arg(lowerer, a)?,
                None => lowerer.fconst(Ty::F64, 1.0),
            };
            Ok(Some(call_ret(
                lowerer,
                "__stats_median_grouped",
                vec![data, interval],
                Ty::F64,
                true,
            )))
        }
        // mean / median keep the exact numeric type (#1827), else the kernel.
        "mean" | "median" => {
            let arg = args
                .first()
                .ok_or_else(|| err(format!("statistics.{method} missing its list argument")))?;
            let (v, elem) = data_list(lowerer, arg)?;
            if let Some((kind, sid)) = exact_elem(lowerer, elem) {
                return Ok(Some(call_ret(
                    lowerer,
                    &format!("__stats_{method}_{kind}"),
                    vec![v],
                    Ty::Struct(sid),
                    true,
                )));
            }
            let flag = real_flag(lowerer, elem)?;
            Ok(Some(call_ret(
                lowerer,
                &format!("zap_stats_{method}"),
                vec![v, flag],
                Ty::F64,
                true,
            )))
        }
        // fmean / geometric_mean always convert to float; fmean also takes
        // optional weights (#1828).
        "fmean" => {
            let arg = args
                .first()
                .ok_or_else(|| err("statistics.fmean missing data"))?;
            if let Some(w) = args
                .get(1)
                .filter(|a| !matches!(a.value, ast::Expr::None(_)))
            {
                let data = to_f64_list(lowerer, arg)?;
                let weights = to_f64_list(lowerer, w)?;
                return Ok(Some(call_ret(
                    lowerer,
                    "__stats_fmean_weighted",
                    vec![data, weights],
                    Ty::F64,
                    true,
                )));
            }
            let (v, flag) = real_or_widened(lowerer, arg)?;
            Ok(Some(call_ret(
                lowerer,
                "zap_stats_fmean",
                vec![v, flag],
                Ty::F64,
                true,
            )))
        }
        "geometric_mean" => {
            let arg = args
                .first()
                .ok_or_else(|| err("statistics.geometric_mean missing data"))?;
            let (v, flag) = real_or_widened(lowerer, arg)?;
            Ok(Some(call_ret(
                lowerer,
                "zap_stats_geometric_mean",
                vec![v, flag],
                Ty::F64,
                true,
            )))
        }
        // harmonic_mean: exact type for Fraction/Decimal, weighted float path,
        // else the kernel (#1827/#1828).
        "harmonic_mean" => {
            let arg = args
                .first()
                .ok_or_else(|| err("statistics.harmonic_mean missing data"))?;
            if let Some(w) = args
                .get(1)
                .filter(|a| !matches!(a.value, ast::Expr::None(_)))
            {
                let data = to_f64_list(lowerer, arg)?;
                let weights = to_f64_list(lowerer, w)?;
                return Ok(Some(call_ret(
                    lowerer,
                    "__stats_harmonic_mean_weighted",
                    vec![data, weights],
                    Ty::F64,
                    true,
                )));
            }
            let (v, elem) = data_list(lowerer, arg)?;
            if let Some((kind, sid)) = exact_elem(lowerer, elem) {
                return Ok(Some(call_ret(
                    lowerer,
                    &format!("__stats_harmonic_mean_{kind}"),
                    vec![v],
                    Ty::Struct(sid),
                    true,
                )));
            }
            let flag = real_flag(lowerer, elem)?;
            Ok(Some(call_ret(
                lowerer,
                "zap_stats_harmonic_mean",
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
            if let Some((kind, sid)) = exact_elem(lowerer, elem) {
                let suffix = format!("{method}_{kind}");
                let ret = if method == "multimode" {
                    Ty::List(elem)
                } else {
                    Ty::Struct(sid)
                };
                return Ok(Some(call_ret(
                    lowerer,
                    &format!("__stats_{suffix}"),
                    vec![list],
                    ret,
                    true,
                )));
            }
            let kind = sort_kind(lowerer, method, elem)?;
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
        // Spread: exact type for Fraction/Decimal (stdev over Fraction is float),
        // else the kernel with a centre.
        "variance" | "pvariance" | "stdev" | "pstdev" => {
            let arg = args
                .first()
                .ok_or_else(|| err(format!("statistics.{method} missing its list argument")))?;
            let (v, elem) = data_list(lowerer, arg)?;
            if let Some((kind, sid)) = exact_elem(lowerer, elem) {
                let population =
                    lowerer.iconst(Ty::I1, i64::from(matches!(method, "pvariance" | "pstdev")));
                let base = if matches!(method, "stdev" | "pstdev") {
                    "stdev"
                } else {
                    "variance"
                };
                let ret = if base == "stdev" && kind == "frac" {
                    Ty::F64
                } else {
                    Ty::Struct(sid)
                };
                return Ok(Some(call_ret(
                    lowerer,
                    &format!("__stats_{base}_{kind}"),
                    vec![v, population],
                    ret,
                    true,
                )));
            }
            let flag = real_flag(lowerer, elem)?;
            let (has_c, centre, centre_word) = lower_centre(lowerer, args.get(1))?;
            Ok(Some(call_ret(
                lowerer,
                &format!("zap_stats_{method}"),
                vec![v, flag, has_c, centre, centre_word],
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
                None => str_const(lowerer, b"exclusive"),
            };
            Ok(Some(call_ret(
                lowerer,
                "zap_stats_quantiles",
                vec![v, flag, nq, method_v],
                Ty::List(Elem::F64),
                true,
            )))
        }
        // covariance over two real lists.
        "covariance" => {
            let (vx, fx) = list_and_flag(
                lowerer,
                args.first()
                    .ok_or_else(|| err("statistics.covariance missing its x argument"))?,
            )?;
            let (vy, fy) = list_and_flag(
                lowerer,
                args.get(1)
                    .ok_or_else(|| err("statistics.covariance missing its y argument"))?,
            )?;
            Ok(Some(call_ret(
                lowerer,
                "zap_stats_covariance",
                vec![vx, fx, vy, fy],
                Ty::F64,
                true,
            )))
        }
        // correlation(x, y, *, method='linear'); 'ranked' and any runtime method
        // route through the prelude dispatcher (#1828).
        "correlation" => {
            let xarg = args
                .first()
                .ok_or_else(|| err("statistics.correlation missing its x argument"))?;
            let yarg = args
                .get(1)
                .ok_or_else(|| err("statistics.correlation missing its y argument"))?;
            if let Some(m) = args
                .get(2)
                .filter(|a| !matches!(a.value, ast::Expr::None(_)))
            {
                let x = to_f64_list(lowerer, xarg)?;
                let y = to_f64_list(lowerer, yarg)?;
                let method_v = lowerer.expr(&m.value)?.0;
                return Ok(Some(call_ret(
                    lowerer,
                    "__stats_correlation_dispatch",
                    vec![x, y, method_v],
                    Ty::F64,
                    true,
                )));
            }
            let (vx, fx) = list_and_flag(lowerer, xarg)?;
            let (vy, fy) = list_and_flag(lowerer, yarg)?;
            Ok(Some(call_ret(
                lowerer,
                "zap_stats_correlation",
                vec![vx, fx, vy, fy],
                Ty::F64,
                true,
            )))
        }
        // `linear_regression(xs, ys[, proportional])` -> LinearRegression (#1828):
        // `.slope`/`.intercept` and still unpackable as `(slope, intercept)`.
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
            let sid = prelude_sid(lowerer, "LinearRegression")?;
            let dest = lowerer.new_value(Ty::Struct(sid));
            lowerer.emit(Inst::StructNew { dest, sid });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: 0,
                val: slope,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: 1,
                val: intercept,
            });
            Ok(Some((dest, Ty::Struct(sid))))
        }
        _ => Ok(None),
    }
}

/// `fmean`/`geometric_mean` over real data use the kernel directly; over
/// Fraction/Decimal they widen to `list[float64]` first (result is float).
fn real_or_widened(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<(Value, Value), LowerError> {
    let (v, elem) = data_list(lowerer, arg)?;
    if let Some((kind, _)) = exact_elem(lowerer, elem) {
        let func = if kind == "frac" {
            "__stats_floats_frac"
        } else {
            "__stats_floats_dec"
        };
        let widened = call_ret(lowerer, func, vec![v], Ty::List(Elem::F64), false).0;
        let flag = lowerer.iconst(Ty::I64, 1);
        return Ok((widened, flag));
    }
    if !matches!(elem, Elem::I64 | Elem::Bool | Elem::F64) {
        return Err(err("statistics expects an iterable of real numbers"));
    }
    let flag = lowerer.iconst(Ty::I64, i64::from(elem == Elem::F64));
    Ok((v, flag))
}
