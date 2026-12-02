//! `math` module — lowering facet (ticket #98, D-0056; epic #1769).
//!
//! Each scalar function widens its argument(s) to `f64` and emits a call to the
//! backing libm wrapper (`zap_math_*`; `math.pow` has its own raising wrapper
//! `zap_math_pow`, distinct from the IEEE `**`-operator `zap_powf`). The
//! domain/range-raising wrappers (#1773) route through `throwing_call` so the
//! `ValueError` / `ArithmeticError` they raise is catchable; the IEEE ones use a
//! plain call. The #505 element-wise array forms keep IEEE results (the
//! `ArrayUnaryOp` path), so only the scalar branch raises. The list reductions
//! (#1774) materialise any iterable argument (list, tuple, set, range, genexpr,
//! …) into a fresh `ZapList`, coercing integer elements to `f64` for the float
//! reductions. Constants (`math.pi`, …) are handled by [`const_lower`].

use zapc_syntax::ast;

use super::support::call_ret;
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "math",
    lower,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "math",
    lower: const_lower,
};

/// Lower a `math.<const>` attribute access to an `f64` constant (ticket #98).
fn const_lower(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    let v = match name {
        "pi" => std::f64::consts::PI,
        "e" => std::f64::consts::E,
        "tau" => std::f64::consts::TAU,
        "inf" => f64::INFINITY,
        "nan" => f64::NAN,
        _ => return None,
    };
    Some((lowerer.fconst(Ty::F64, v), Ty::F64))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // Unary libm wrappers. The tuple is (runtime fn, element-wise array op or
    // None, raises). A raising scalar wrapper (#1773) routes through
    // `throwing_call`; the array form always stays IEEE.
    let unary: Option<(&str, Option<ArrayMathOp>, bool)> = match method {
        "sqrt" => Some(("zap_math_sqrt", Some(ArrayMathOp::Sqrt), true)),
        "exp" => Some(("zap_math_exp", Some(ArrayMathOp::Exp), true)),
        "log2" => Some(("zap_math_log2", None, true)),
        "log10" => Some(("zap_math_log10", None, true)),
        "sin" => Some(("zap_math_sin", Some(ArrayMathOp::Sin), true)),
        "cos" => Some(("zap_math_cos", Some(ArrayMathOp::Cos), true)),
        "tan" => Some(("zap_math_tan", Some(ArrayMathOp::Tan), true)),
        "asin" => Some(("zap_math_asin", None, true)),
        "acos" => Some(("zap_math_acos", None, true)),
        "atan" => Some(("zap_math_atan", None, false)),
        "floor" => Some(("zap_math_floor", None, false)),
        "ceil" => Some(("zap_math_ceil", None, false)),
        "round" => Some(("zap_math_round", None, false)),
        "trunc" => Some(("zap_math_trunc", None, false)),
        "fabs" => Some(("zap_math_fabs", Some(ArrayMathOp::Fabs), false)),
        "degrees" => Some(("zap_math_degrees", None, false)),
        "radians" => Some(("zap_math_radians", None, false)),
        "sinh" => Some(("zap_math_sinh", None, true)),
        "cosh" => Some(("zap_math_cosh", None, true)),
        "tanh" => Some(("zap_math_tanh", None, false)),
        "asinh" => Some(("zap_math_asinh", None, false)),
        "acosh" => Some(("zap_math_acosh", None, true)),
        "atanh" => Some(("zap_math_atanh", None, true)),
        "expm1" => Some(("zap_math_expm1", None, true)),
        "log1p" => Some(("zap_math_log1p", None, true)),
        "exp2" => Some(("zap_math_exp2", None, true)),
        "cbrt" => Some(("zap_math_cbrt", None, false)),
        "gamma" => Some(("zap_math_gamma", None, true)),
        "lgamma" => Some(("zap_math_lgamma", None, true)),
        "erf" => Some(("zap_math_erf", None, false)),
        "erfc" => Some(("zap_math_erfc", None, false)),
        "ulp" => Some(("zap_math_ulp", None, false)),
        _ => None,
    };
    if let Some((func, array_op, throwing)) = unary {
        return Ok(Some(unary_or_array(
            lowerer, method, func, array_op, throwing, args,
        )?));
    }

    match method {
        // `log(x)` (natural log, array-mapped, raises) or `log(x, base)` (#1775).
        "log" => {
            if args.len() >= 2 {
                let x = f64_arg(lowerer, "log", args, 0)?;
                let base = f64_arg(lowerer, "log", args, 1)?;
                Ok(Some(call_ret(
                    lowerer,
                    "zap_math_log_base",
                    vec![x, base],
                    Ty::F64,
                    true,
                )))
            } else {
                Ok(Some(unary_or_array(
                    lowerer,
                    "log",
                    "zap_math_log",
                    Some(ArrayMathOp::Log),
                    true,
                    args,
                )?))
            }
        }
        // Two-argument float forms. `pow` uses its own raising wrapper; fmod /
        // remainder raise on a domain violation; atan2 / copysign / fmax / fmin
        // are IEEE.
        "pow" => Ok(Some(binary(lowerer, "zap_math_pow", args, true)?)),
        "atan2" => Ok(Some(binary(lowerer, "zap_math_atan2", args, false)?)),
        "fmod" => Ok(Some(binary(lowerer, "zap_math_fmod", args, true)?)),
        "copysign" => Ok(Some(binary(lowerer, "zap_math_copysign", args, false)?)),
        "remainder" => Ok(Some(binary(lowerer, "zap_math_remainder", args, true)?)),
        "fmax" => Ok(Some(binary(lowerer, "zap_math_fmax", args, false)?)),
        "fmin" => Ok(Some(binary(lowerer, "zap_math_fmin", args, false)?)),
        // `hypot(*coordinates)` (#1775): the scaled libm `hypot` folded pairwise
        // (hypot(0, x) == |x|), so it never spuriously overflows.
        "hypot" => Ok(Some(hypot_variadic(lowerer, args)?)),
        "ldexp" => Ok(Some(ldexp(lowerer, args)?)),
        // `nextafter(x, y)` (IEEE) or `nextafter(x, y, steps)` (#1775, raises on
        // negative steps).
        "nextafter" => {
            let x = f64_arg(lowerer, "nextafter", args, 0)?;
            let y = f64_arg(lowerer, "nextafter", args, 1)?;
            if args.get(2).is_some() {
                let steps = i64_arg(lowerer, "nextafter", args, 2)?;
                Ok(Some(call_ret(
                    lowerer,
                    "zap_math_nextafter_steps",
                    vec![x, y, steps],
                    Ty::F64,
                    true,
                )))
            } else {
                Ok(Some(call_ret(
                    lowerer,
                    "zap_math_nextafter",
                    vec![x, y],
                    Ty::F64,
                    false,
                )))
            }
        }
        "isfinite" => Ok(Some(predicate(lowerer, "zap_math_isfinite", args)?)),
        "isnan" => Ok(Some(predicate(lowerer, "zap_math_isnan", args)?)),
        "isinf" => Ok(Some(predicate(lowerer, "zap_math_isinf", args)?)),
        "isnormal" => Ok(Some(predicate(lowerer, "zap_math_isnormal", args)?)),
        "issubnormal" => Ok(Some(predicate(lowerer, "zap_math_issubnormal", args)?)),
        "signbit" => Ok(Some(predicate(lowerer, "zap_math_signbit", args)?)),
        "isclose" => Ok(Some(isclose(lowerer, args)?)),
        // Integer math. `gcd` / `lcm` are variadic (folded pairwise, identity 0 /
        // 1); all of them raise on overflow / a domain violation.
        "gcd" => Ok(Some(int_fold(lowerer, "zap_math_gcd", args, 0)?)),
        "lcm" => Ok(Some(int_fold(lowerer, "zap_math_lcm", args, 1)?)),
        "comb" => Ok(Some(int_binary(lowerer, "zap_math_comb", args, true)?)),
        "perm" => Ok(Some(perm(lowerer, args)?)),
        "factorial" => Ok(Some(int_unary(lowerer, "zap_math_factorial", args, true)?)),
        "isqrt" => Ok(Some(int_unary(lowerer, "zap_math_isqrt", args, true)?)),
        // `fma(x, y, z)` — explicit fused multiply-add (#946), raises (#1773).
        "fma" => Ok(Some(ternary(lowerer, "zap_math_fma", args, true)?)),
        // Tuple-returning decompositions (no raising).
        "modf" => Ok(Some(modf(lowerer, args)?)),
        "frexp" => Ok(Some(frexp(lowerer, args)?)),
        // Reductions over any iterable (#1774).
        "prod" => Ok(Some(prod(lowerer, args)?)),
        "fsum" => {
            let list = materialize_f64_list(lowerer, &args[0].value)?;
            Ok(Some(call_ret(
                lowerer,
                "zap_math_fsum",
                vec![list],
                Ty::F64,
                true,
            )))
        }
        "dist" => {
            let p = materialize_f64_list(lowerer, &args[0].value)?;
            let q = materialize_f64_list(lowerer, &args[1].value)?;
            Ok(Some(call_ret(
                lowerer,
                "zap_math_dist",
                vec![p, q],
                Ty::F64,
                true,
            )))
        }
        "sumprod" => Ok(Some(sumprod(lowerer, args)?)),
        _ => Ok(None),
    }
}

/// `math.<fn>(x)`: a scalar `func(f64) -> f64` (raising when `throwing`), or —
/// when `x` is a numeric `array` — an element-wise map over it (#505, D-0168),
/// which stays IEEE (no raising). A function with no array op rejects an array.
fn unary_or_array(
    lowerer: &mut FnLower,
    method: &str,
    func: &str,
    array_op: Option<ArrayMathOp>,
    throwing: bool,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let arg = args
        .first()
        .ok_or_else(|| err(format!("math.{method} missing its argument")))?;
    let (v, t) = lowerer.expr(&arg.value)?;
    if let Ty::Array(dt, ndim) = t {
        let op = array_op.ok_or_else(|| {
            err(format!(
                "math.{method} is not supported on arrays yet (try sqrt/exp/log/sin/cos/tan/fabs)"
            ))
        })?;
        let out = if matches!(dt, Dtype::F32) {
            Dtype::F32
        } else {
            Dtype::F64
        };
        let dest = lowerer.new_value(Ty::Array(out, ndim));
        lowerer.emit(Inst::ArrayUnaryOp {
            dest,
            op,
            out,
            src: v,
            src_dtype: dt,
        });
        Ok((dest, Ty::Array(out, ndim)))
    } else {
        let x = lowerer.coerce(v, t, Ty::F64);
        Ok(call_ret(lowerer, func, vec![x], Ty::F64, throwing))
    }
}

/// `func(f64, f64) -> f64` (raising when `throwing`).
fn binary(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
    throwing: bool,
) -> Result<(Value, Ty), LowerError> {
    let a = f64_arg(lowerer, func, args, 0)?;
    let b = f64_arg(lowerer, func, args, 1)?;
    Ok(call_ret(lowerer, func, vec![a, b], Ty::F64, throwing))
}

/// `func(f64, f64, f64) -> f64` (the explicit `fma`, #946; raises, #1773).
fn ternary(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
    throwing: bool,
) -> Result<(Value, Ty), LowerError> {
    let a = f64_arg(lowerer, func, args, 0)?;
    let b = f64_arg(lowerer, func, args, 1)?;
    let c = f64_arg(lowerer, func, args, 2)?;
    Ok(call_ret(lowerer, func, vec![a, b, c], Ty::F64, throwing))
}

/// `math.hypot(*coordinates)` -> f64 (#1775): fold the scaled libm `hypot`
/// pairwise from 0, so hypot() == 0.0, hypot(x) == |x|, hypot(a, b, c) ==
/// sqrt(a^2 + b^2 + c^2). IEEE (libm hypot is overflow-safe).
fn hypot_variadic(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let mut acc = lowerer.fconst(Ty::F64, 0.0);
    for i in 0..args.len() {
        let c = f64_arg(lowerer, "hypot", args, i)?;
        let d = lowerer.new_value(Ty::F64);
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: "zap_math_hypot".to_string(),
            args: vec![acc, c],
        });
        acc = d;
    }
    Ok((acc, Ty::F64))
}

/// `func(f64) -> i64` (0/1), reduced to an `i1` boolean. The classification
/// predicates never raise.
fn predicate(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let x = f64_arg(lowerer, func, args, 0)?;
    let r = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(r),
        func: func.to_string(),
        args: vec![x],
    });
    let z = lowerer.iconst(Ty::I64, 0);
    let d = lowerer.new_value(Ty::I1);
    lowerer.emit(Inst::ICmp {
        dest: d,
        pred: CmpPred::Ne,
        lhs: r,
        rhs: z,
    });
    Ok((d, Ty::I1))
}

/// Lower argument `i` and widen it to `f64`. A `math` scalar function does not
/// accept an array argument (only the element-wise-mapped forms do, via
/// [`unary_or_array`]); reject one here with a clear message (#1770 — sema types
/// an array as `Unknown`, so the check must be in lowering).
fn f64_arg(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
    i: usize,
) -> Result<Value, LowerError> {
    let arg = args
        .get(i)
        .ok_or_else(|| err(format!("math.{func} missing argument {i}")))?;
    let (v, t) = lowerer.expr(&arg.value)?;
    if let Ty::Array(..) = t {
        return Err(err(format!(
            "math.{func}() does not accept an array argument"
        )));
    }
    Ok(lowerer.coerce(v, t, Ty::F64))
}

/// Lower integer argument `i` to `i64`. A `uint64` whose value exceeds
/// `INT64_MAX` is reinterpreted through a checked narrowing that raises a clear
/// `ArithmeticError` instead of reading it as a negative number (#1771). An
/// array argument is rejected.
fn i64_arg(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
    i: usize,
) -> Result<Value, LowerError> {
    let arg = args
        .get(i)
        .ok_or_else(|| err(format!("math.{func} missing argument {i}")))?;
    let (v, t) = lowerer.expr(&arg.value)?;
    if let Ty::Array(..) = t {
        return Err(err(format!(
            "math.{func}() does not accept an array argument"
        )));
    }
    if matches!(t, Ty::U64) {
        // Values above INT64_MAX cannot be represented in the signed domain.
        let checked = lowerer.new_value(Ty::I64);
        lowerer.throwing_call(Some(checked), "zap_math_checked_u64_as_i64", vec![v]);
        return Ok(checked);
    }
    Ok(lowerer.coerce(v, t, Ty::I64))
}

/// `ldexp(x, e)` -> `f64`: x widens to `f64`, e to `i64`; raises on a range
/// overflow (#1773).
fn ldexp(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let x = f64_arg(lowerer, "ldexp", args, 0)?;
    let e = i64_arg(lowerer, "ldexp", args, 1)?;
    Ok(call_ret(
        lowerer,
        "zap_math_ldexp",
        vec![x, e],
        Ty::F64,
        true,
    ))
}

/// `isclose(a, b, rel_tol=1e-9, abs_tol=0.0)` -> bool. Tolerances default when
/// omitted; a negative tolerance raises, so the call is a `throwing_call`.
fn isclose(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let a = f64_arg(lowerer, "isclose", args, 0)?;
    let b = f64_arg(lowerer, "isclose", args, 1)?;
    let rel_tol = match args.get(2) {
        Some(_) => f64_arg(lowerer, "isclose", args, 2)?,
        None => lowerer.fconst(Ty::F64, 1e-9),
    };
    let abs_tol = match args.get(3) {
        Some(_) => f64_arg(lowerer, "isclose", args, 3)?,
        None => lowerer.fconst(Ty::F64, 0.0),
    };
    let word = lowerer.new_value(Ty::I64);
    lowerer.throwing_call(Some(word), "zap_math_isclose", vec![a, b, rel_tol, abs_tol]);
    let zero = lowerer.iconst(Ty::I64, 0);
    let d = lowerer.new_value(Ty::I1);
    lowerer.emit(Inst::ICmp {
        dest: d,
        pred: CmpPred::Ne,
        lhs: word,
        rhs: zero,
    });
    Ok((d, Ty::I1))
}

/// `gcd(*ints)` / `lcm(*ints)` -> `i64`: fold the binary runtime function from
/// the identity (`gcd` 0, `lcm` 1). gcd(0, x) == |x| and lcm(1, x) == |x|, so
/// the 0- and 1-argument Python forms fall out (gcd() == 0, lcm() == 1,
/// gcd(x) == |x|). Each step raises on overflow (#1771).
fn int_fold(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
    identity: i64,
) -> Result<(Value, Ty), LowerError> {
    let mut acc = lowerer.iconst(Ty::I64, identity);
    for i in 0..args.len() {
        let x = i64_arg(lowerer, func, args, i)?;
        acc = call_ret(lowerer, func, vec![acc, x], Ty::I64, true).0;
    }
    Ok((acc, Ty::I64))
}

/// `func(i64, i64) -> i64` (comb). Raises on a domain violation / overflow.
fn int_binary(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
    throwing: bool,
) -> Result<(Value, Ty), LowerError> {
    let a = i64_arg(lowerer, func, args, 0)?;
    let b = i64_arg(lowerer, func, args, 1)?;
    Ok(call_ret(lowerer, func, vec![a, b], Ty::I64, throwing))
}

/// `perm(n)` == `perm(n, n)` == n!, `perm(n, k)` the falling factorial (#1775).
fn perm(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let n = i64_arg(lowerer, "perm", args, 0)?;
    let k = match args.get(1) {
        Some(_) => i64_arg(lowerer, "perm", args, 1)?,
        None => n, // perm(n) selects all n: perm(n, n) == n!
    };
    Ok(call_ret(
        lowerer,
        "zap_math_perm",
        vec![n, k],
        Ty::I64,
        true,
    ))
}

/// `func(i64) -> i64` (factorial/isqrt); both raise, so `throwing` is `true`.
fn int_unary(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
    throwing: bool,
) -> Result<(Value, Ty), LowerError> {
    let a = i64_arg(lowerer, func, args, 0)?;
    Ok(call_ret(lowerer, func, vec![a], Ty::I64, throwing))
}

/// `modf(x)` -> `(frac, int_part)` (two `f64` component calls assembled into a
/// `(float64, float64)` tuple).
fn modf(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let x = f64_arg(lowerer, "modf", args, 0)?;
    let frac = lowerer.new_value(Ty::F64);
    lowerer.emit(Inst::Call {
        dest: Some(frac),
        func: "zap_math_modf_frac".to_string(),
        args: vec![x],
    });
    let ipart = lowerer.new_value(Ty::F64);
    lowerer.emit(Inst::Call {
        dest: Some(ipart),
        func: "zap_math_modf_ipart".to_string(),
        args: vec![x],
    });
    Ok(build_pair(lowerer, frac, Ty::F64, ipart, Ty::F64))
}

/// `frexp(x)` -> `(mantissa, exponent)` as a `(float64, int)` tuple.
fn frexp(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let x = f64_arg(lowerer, "frexp", args, 0)?;
    let mant = lowerer.new_value(Ty::F64);
    lowerer.emit(Inst::Call {
        dest: Some(mant),
        func: "zap_math_frexp_mant".to_string(),
        args: vec![x],
    });
    let exp = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(exp),
        func: "zap_math_frexp_exp".to_string(),
        args: vec![x],
    });
    Ok(build_pair(lowerer, mant, Ty::F64, exp, Ty::I64))
}

/// Assemble a two-field tuple value `(a: at, b: bt)`.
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

/// Materialise an arbitrary iterable argument into a fresh `list[f64]`, coercing
/// each integer element to `f64` (#1774). Used by the float reductions `fsum` /
/// `dist`, which read every element as a double.
fn materialize_f64_list(lowerer: &mut FnLower, expr: &ast::Expr) -> Result<Value, LowerError> {
    let list = lowerer.new_value(Ty::List(Elem::F64));
    lowerer.emit(Inst::Call {
        dest: Some(list),
        func: "zap_list_new".to_string(),
        args: vec![],
    });
    lowerer.iterate(expr, |s, v, t| {
        if let Ty::Array(..) = t {
            return Err(err("math reduction does not accept an array element"));
        }
        let fv = s.coerce(v, t, Ty::F64);
        s.emit(Inst::Call {
            dest: None,
            func: "zap_list_push_f64".to_string(),
            args: vec![list, fv],
        });
        Ok(())
    })?;
    Ok(list)
}

/// `prod(iterable, start=1)` -> element-typed (#1774): materialise the iterable
/// (element kind inferred), call the matching `zap_math_prod_{i64,f64}`, then
/// multiply by `start` when given (a float `start` promotes the result).
fn prod(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (list, lt) = lowerer.lower_list_from_iterable(&args[0].value)?;
    let Ty::List(elem) = lt else {
        return Err(err("math.prod() expects an iterable argument"));
    };
    let (suffix, ret) = match elem {
        Elem::F64 => ("f64", Ty::F64),
        Elem::I64 | Elem::Bool | Elem::Char => ("i64", Ty::I64),
        _ => return Err(err("math.prod() needs an iterable of int or float")),
    };
    let (mut acc, mut ret_ty) = call_ret(
        lowerer,
        &format!("zap_math_prod_{suffix}"),
        vec![list],
        ret,
        false,
    );
    if let Some(start_arg) = args.get(1) {
        let (sv, st) = lowerer.expr(&start_arg.value)?;
        // A float start promotes an integer product to float.
        if st.is_float() && ret_ty != Ty::F64 {
            let pf = lowerer.coerce(acc, ret_ty, Ty::F64);
            acc = pf;
            ret_ty = Ty::F64;
        }
        let start = lowerer.coerce(sv, st, ret_ty);
        let d = lowerer.new_value(ret_ty);
        lowerer.emit(Inst::Bin {
            dest: d,
            op: BinOp::Mul,
            lhs: start,
            rhs: acc,
        });
        acc = d;
    }
    Ok((acc, ret_ty))
}

/// `sumprod(p, q)` (#1774): both int -> `_i64`; both float -> `_f64`; mixed ->
/// `_f64x` (each list read as int or float per a flag). Raises on a length
/// mismatch.
fn sumprod(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (p, pt) = lowerer.lower_list_from_iterable(&args[0].value)?;
    let (q, qt) = lowerer.lower_list_from_iterable(&args[1].value)?;
    let p_float = matches!(pt, Ty::List(Elem::F64));
    let q_float = matches!(qt, Ty::List(Elem::F64));
    if !p_float && !q_float {
        return Ok(call_ret(
            lowerer,
            "zap_math_sumprod_i64",
            vec![p, q],
            Ty::I64,
            true,
        ));
    }
    if p_float && q_float {
        return Ok(call_ret(
            lowerer,
            "zap_math_sumprod_f64",
            vec![p, q],
            Ty::F64,
            true,
        ));
    }
    let pf = lowerer.iconst(Ty::I64, i64::from(p_float));
    let qf = lowerer.iconst(Ty::I64, i64::from(q_float));
    Ok(call_ret(
        lowerer,
        "zap_math_sumprod_f64x",
        vec![p, pf, q, qf],
        Ty::F64,
        true,
    ))
}
