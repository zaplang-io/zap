//! `random` module — lowering facet (ticket #98, D-0056; NumPy `Generator`
//! #930/#931, D-0189).
//!
//! Two coexisting surfaces (see the sema facet). The pre-existing xoshiro
//! generator lowers `seed`/`random`/`uniform`/`randint`/`choice`/`shuffle` to the
//! module-level `zap_random_*` calls. The NumPy-compatible PCG64 `Generator`
//! (D-0189): `default_rng(seed)` allocates an opaque handle (`zap_random_default_
//! rng*`); each draw lowers to a scalar `zap_random_gen_<dist>` call, or — when a
//! `size=` keyword is present — allocates a result array (int or shape-tuple) and
//! lowers to the matching `..._fill` call that writes the draws. `choice` fills an
//! i64 index array (scalar form reads element 0); `shuffle` permutes in place;
//! `permutation` returns a shuffled arange (int arg) or a shuffled copy (array).
//!
//! Dispatch: the NumPy-only method names always take the handle path; the four
//! names shared with the Python surface (`random`/`uniform`/`choice`/`shuffle`)
//! take it when their first positional argument is the opaque Generator.

use zapc_syntax::ast;
use zapc_syntax::seam_sigs::{
    random_generator_option, random_has_generator_overload, seam_method_params,
};

use super::support::{call_ret, call_void};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "random",
    lower,
};

/// The positional (unnamed) argument expressions, in order.
fn positional(args: &[ast::Arg]) -> Vec<&ast::Expr> {
    args.iter()
        .filter(|a| a.name.is_none())
        .map(|a| &a.value)
        .collect()
}

/// A named keyword argument's expression, if present.
fn kw<'a>(args: &'a [ast::Arg], name: &str) -> Option<&'a ast::Expr> {
    args.iter()
        .find(|a| a.name.as_deref() == Some(name))
        .map(|a| &a.value)
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // default_rng: construct a handle (no generator argument).
    if method == "default_rng" {
        let pos = positional(args);
        let ty = Ty::Struct(lowerer.ctx.random_generator_sid);
        let d = lowerer.new_value(ty);
        if pos
            .first()
            .map_or(true, |expr| matches!(expr, ast::Expr::None(_)))
        {
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_random_default_rng_entropy".to_string(),
                args: vec![],
            });
        } else {
            let (v, t) = lowerer.expr(pos[0])?;
            let seed = lowerer.coerce(v, t, Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_random_default_rng".to_string(),
                args: vec![seed],
            });
        }
        return Ok(Some((d, ty)));
    }
    if matches!(method, "Random" | "SystemRandom") {
        let system = method == "SystemRandom";
        let sid = if system {
            lowerer.ctx.random_system_sid
        } else {
            lowerer.ctx.random_instance_sid
        };
        let mode = lowerer.iconst(Ty::I64, i64::from(system));
        let (rng, ty) = call_ret(
            lowerer,
            "zap_random_new",
            vec![mode],
            Ty::Struct(sid),
            false,
        );
        if !system {
            lower_seed(lowerer, rng, args.first())?;
        }
        return Ok(Some((rng, ty)));
    }
    let numpy_params = seam_method_params("random.Generator", method);
    if numpy_params.is_none() {
        let rng = module_generator(lowerer);
        return lower_python(lowerer, method, args, rng);
    }
    let materialized;
    let args = if random_has_generator_overload(method) || args.iter().any(|arg| arg.name.is_some())
    {
        materialized = lowerer.materialize_seam_args(args, None)?;
        &materialized
    } else {
        args
    };
    let first = args
        .first()
        .filter(|arg| arg.name.is_none())
        .map(|arg| lowerer.expr(&arg.value))
        .transpose()?;
    if !random_has_generator_overload(method)
        || first.is_some_and(|(_, ty)| ty == Ty::Struct(lowerer.ctx.random_generator_sid))
    {
        let (g, _) = first.ok_or_else(|| err("random: missing Generator"))?;
        let (options, operands): (Vec<_>, Vec<_>) = args.iter().cloned().partition(|arg| {
            arg.name
                .as_deref()
                .is_some_and(|name| random_generator_option(method, name))
        });
        let mut ordered = super::reorder_seam_args(
            "random.Generator",
            method,
            numpy_params.expect("registered Generator method"),
            &operands,
        );
        ordered.extend(options);
        return lower_numpy(lowerer, method, &ordered, g);
    }
    let params = seam_method_params("random", method).expect("registered overload");
    let ordered = super::reorder_seam_args("random", method, params, args);
    let rng = module_generator(lowerer);
    lower_python(lowerer, method, &ordered, rng)
}

pub(in crate::lower) fn lower_random_method(
    lowerer: &mut FnLower,
    rng: Value,
    method: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let params =
        seam_method_params("random", method).ok_or_else(|| err("unknown random method"))?;
    let ordered = super::lower_seam_args(lowerer, "random", method, params, args)?;
    lower_python(lowerer, method, &ordered, rng)?.ok_or_else(|| err("unknown random method"))
}

fn module_generator(lowerer: &mut FnLower) -> Value {
    let v = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::NullConst { dest: v });
    v
}

// ---- NumPy `Generator` surface ----

/// Lower a `size=` keyword to a freshly allocated result array of `dtype`,
/// returning `(array, ndim)`; `None` when size is omitted or None (a scalar draw).
/// `size` is an int (1-D) or a shape tuple (N-D).
fn size_array(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    dtype: Dtype,
) -> Result<Option<(Value, u8)>, LowerError> {
    let Some(e) = kw(args, "size").filter(|e| !matches!(e, ast::Expr::None(_))) else {
        return Ok(None);
    };
    let (value, ty) = lowerer.expr(e)?;
    let dims = match ty {
        Ty::Struct(sid) => {
            let fields = lowerer
                .plain_tuple_fields(sid)
                .ok_or_else(|| err("random size expects a shape tuple"))?;
            fields
                .iter()
                .enumerate()
                .map(|(i, ty)| {
                    let dimension = lowerer.field_get(value, sid, i as u32, *ty);
                    lowerer.coerce(dimension, *ty, Ty::I64)
                })
                .collect::<Vec<_>>()
        }
        _ => vec![lowerer.coerce(value, ty, Ty::I64)],
    };
    let rank = dims.len() as u8;
    Ok(Some((
        lowerer.array_alloc_shaped(dtype, &dims),
        rank.max(1),
    )))
}

/// A required positional parameter lowered to `f64`.
fn f64_req(lowerer: &mut FnLower, pos: &[&ast::Expr], i: usize) -> Result<Value, LowerError> {
    let e = pos.get(i).ok_or_else(|| err("random: missing argument"))?;
    let (v, t) = lowerer.expr(e)?;
    Ok(lowerer.coerce(v, t, Ty::F64))
}
/// A required positional parameter lowered to `i64`.
fn i64_req(lowerer: &mut FnLower, pos: &[&ast::Expr], i: usize) -> Result<Value, LowerError> {
    let e = pos.get(i).ok_or_else(|| err("random: missing argument"))?;
    let (v, t) = lowerer.expr(e)?;
    Ok(lowerer.coerce(v, t, Ty::I64))
}
/// An optional positional `f64` parameter, defaulting to `default`.
fn f64_opt(
    lowerer: &mut FnLower,
    pos: &[&ast::Expr],
    i: usize,
    default: f64,
) -> Result<Value, LowerError> {
    match pos.get(i) {
        Some(e) => {
            let (v, t) = lowerer.expr(e)?;
            Ok(lowerer.coerce(v, t, Ty::F64))
        }
        None => Ok(lowerer.fconst(Ty::F64, default)),
    }
}
/// A boolean-ish keyword lowered to an `i64` flag (0/1), defaulting to `default`.
fn flag_kw(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    name: &str,
    default: i64,
) -> Result<Value, LowerError> {
    match kw(args, name) {
        Some(e) => {
            let (v, t) = lowerer.expr(e)?;
            Ok(lowerer.coerce(v, t, Ty::I64))
        }
        None => Ok(lowerer.iconst(Ty::I64, default)),
    }
}

/// Emit either a scalar draw (`sfn(g, rest...)`) or, when `size=` is present, an
/// array fill (`ffn(g, arr, rest...)`) into a freshly shaped array.
fn draw(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    dtype: Dtype,
    sfn: &str,
    ffn: &str,
    g: Value,
    rest: Vec<Value>,
) -> Result<(Value, Ty), LowerError> {
    // The scalar element type follows the dtype (f64 draws vs i64 draws).
    let scalar_ty = if matches!(dtype, Dtype::I64) {
        Ty::I64
    } else {
        Ty::F64
    };
    if let Some((arr, nd)) = size_array(lowerer, args, dtype)? {
        let mut a = vec![g, arr];
        a.extend(rest);
        lowerer.emit(Inst::Call {
            dest: None,
            func: ffn.to_string(),
            args: a,
        });
        Ok((arr, Ty::Array(dtype, nd)))
    } else {
        let mut a = vec![g];
        a.extend(rest);
        let d = lowerer.new_value(scalar_ty);
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: sfn.to_string(),
            args: a,
        });
        Ok((d, scalar_ty))
    }
}

fn lower_numpy(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
    g: Value,
) -> Result<Option<(Value, Ty)>, LowerError> {
    let pos = positional(args);
    let r = match method {
        "random" => draw(
            lowerer,
            args,
            Dtype::F64,
            "zap_random_gen_random",
            "zap_random_gen_random_fill",
            g,
            vec![],
        )?,
        "standard_normal" => draw(
            lowerer,
            args,
            Dtype::F64,
            "zap_random_gen_standard_normal",
            "zap_random_gen_standard_normal_fill",
            g,
            vec![],
        )?,
        "standard_exponential" => draw(
            lowerer,
            args,
            Dtype::F64,
            "zap_random_gen_standard_exponential",
            "zap_random_gen_standard_exponential_fill",
            g,
            vec![],
        )?,
        "uniform" => {
            let lo = f64_req(lowerer, &pos, 1)?;
            let hi = f64_req(lowerer, &pos, 2)?;
            draw(
                lowerer,
                args,
                Dtype::F64,
                "zap_random_gen_uniform",
                "zap_random_gen_uniform_fill",
                g,
                vec![lo, hi],
            )?
        }
        "normal" => {
            let loc = f64_opt(lowerer, &pos, 1, 0.0)?;
            let scale = f64_opt(lowerer, &pos, 2, 1.0)?;
            draw(
                lowerer,
                args,
                Dtype::F64,
                "zap_random_gen_normal",
                "zap_random_gen_normal_fill",
                g,
                vec![loc, scale],
            )?
        }
        "exponential" => {
            let scale = f64_opt(lowerer, &pos, 1, 1.0)?;
            draw(
                lowerer,
                args,
                Dtype::F64,
                "zap_random_gen_exponential",
                "zap_random_gen_exponential_fill",
                g,
                vec![scale],
            )?
        }
        "standard_gamma" => {
            let shape = f64_req(lowerer, &pos, 1)?;
            draw(
                lowerer,
                args,
                Dtype::F64,
                "zap_random_gen_standard_gamma",
                "zap_random_gen_standard_gamma_fill",
                g,
                vec![shape],
            )?
        }
        "gamma" => {
            let shape = f64_req(lowerer, &pos, 1)?;
            let scale = f64_opt(lowerer, &pos, 2, 1.0)?;
            draw(
                lowerer,
                args,
                Dtype::F64,
                "zap_random_gen_gamma",
                "zap_random_gen_gamma_fill",
                g,
                vec![shape, scale],
            )?
        }
        "beta" => {
            let a = f64_req(lowerer, &pos, 1)?;
            let b = f64_req(lowerer, &pos, 2)?;
            draw(
                lowerer,
                args,
                Dtype::F64,
                "zap_random_gen_beta",
                "zap_random_gen_beta_fill",
                g,
                vec![a, b],
            )?
        }
        "integers" => {
            let lo = i64_req(lowerer, &pos, 1)?;
            let hi = i64_req(lowerer, &pos, 2)?;
            let endpoint = flag_kw(lowerer, args, "endpoint", 0)?;
            draw(
                lowerer,
                args,
                Dtype::I64,
                "zap_random_gen_integers",
                "zap_random_gen_integers_fill",
                g,
                vec![lo, hi, endpoint],
            )?
        }
        "poisson" => {
            let lam = f64_opt(lowerer, &pos, 1, 1.0)?;
            draw(
                lowerer,
                args,
                Dtype::I64,
                "zap_random_gen_poisson",
                "zap_random_gen_poisson_fill",
                g,
                vec![lam],
            )?
        }
        "binomial" => {
            let n = i64_req(lowerer, &pos, 1)?;
            let p = f64_req(lowerer, &pos, 2)?;
            draw(
                lowerer,
                args,
                Dtype::I64,
                "zap_random_gen_binomial",
                "zap_random_gen_binomial_fill",
                g,
                vec![n, p],
            )?
        }
        "choice" => lower_choice(lowerer, args, &pos, g)?,
        "shuffle" => {
            let (arr, _) = lowerer.expr(pos[1])?;
            lowerer.emit(Inst::Call {
                dest: None,
                func: "zap_random_gen_shuffle".to_string(),
                args: vec![g, arr],
            });
            (lowerer.iconst(Ty::I32, 0), Ty::I32)
        }
        "permutation" => {
            let (x, xt) = lowerer.expr(pos[1])?;
            match xt {
                Ty::Array(dt, nd) => {
                    let d = lowerer.new_value(Ty::Array(dt, nd));
                    lowerer.emit(Inst::Call {
                        dest: Some(d),
                        func: "zap_random_gen_permutation".to_string(),
                        args: vec![g, x],
                    });
                    (d, Ty::Array(dt, nd))
                }
                _ => {
                    let n = lowerer.coerce(x, xt, Ty::I64);
                    let out = Ty::Array(Dtype::I64, 1);
                    let d = lowerer.new_value(out);
                    lowerer.emit(Inst::Call {
                        dest: Some(d),
                        func: "zap_random_gen_permutation_n".to_string(),
                        args: vec![g, n],
                    });
                    (d, out)
                }
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(r))
}

/// `choice(g, a, size=, replace=, p=, shuffle=)` — `a` is an int population, so
/// the result is an i64 index (scalar) or index array (with `size=`). Fills an
/// i64 array via `zap_random_gen_choice_fill`; the scalar form reads element 0.
fn lower_choice(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    pos: &[&ast::Expr],
    g: Value,
) -> Result<(Value, Ty), LowerError> {
    let pop = i64_req(lowerer, pos, 1)?;
    let replace = flag_kw(lowerer, args, "replace", 1)?;
    let shuffle = flag_kw(lowerer, args, "shuffle", 1)?;
    let p = match kw(args, "p") {
        Some(e) if !matches!(e, ast::Expr::None(_)) => lowerer.expr(e)?.0,
        _ => {
            let n = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::NullConst { dest: n });
            n
        }
    };
    // Sampling more than the population without replacement raises a catchable
    // `ValueError` in the runtime (#1566), so the fill carries an unwind edge to
    // a `try` in the calling frame.
    if let Some((arr, nd)) = size_array(lowerer, args, Dtype::I64)? {
        lowerer.throwing_call(
            None,
            "zap_random_gen_choice_fill",
            vec![g, arr, pop, replace, p, shuffle],
        );
        Ok((arr, Ty::Array(Dtype::I64, nd)))
    } else {
        let one = lowerer.iconst(Ty::I64, 1);
        let arr = lowerer.array_alloc_shaped(Dtype::I64, &[one]);
        lowerer.throwing_call(
            None,
            "zap_random_gen_choice_fill",
            vec![g, arr, pop, replace, p, shuffle],
        );
        let zero = lowerer.iconst(Ty::I64, 0);
        let d = lowerer.new_value(Ty::I64);
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: "zap_array_get_i64".to_string(),
            args: vec![arr, zero],
        });
        Ok((d, Ty::I64))
    }
}

// ---- pre-existing Python xoshiro surface ----

fn lower_python(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
    rng: Value,
) -> Result<Option<(Value, Ty)>, LowerError> {
    let result = match method {
        "seed" => {
            lower_seed(lowerer, rng, args.first())?;
            (lowerer.iconst(Ty::I32, 0), Ty::I32)
        }
        "random" => call_ret(lowerer, "zap_random_f64", vec![rng], Ty::F64, true),
        "getstate" => call_ret(
            lowerer,
            "zap_random_getstate",
            vec![rng],
            Ty::Struct(lowerer.ctx.random_state_sid),
            true,
        ),
        "setstate" => {
            let (state, _) = lowerer.expr(&args[0].value)?;
            call_void(lowerer, "zap_random_setstate", vec![rng, state], true)
        }
        "uniform" => {
            let pos = positional(args);
            let a = f64_req(lowerer, &pos, 0)?;
            let b = f64_req(lowerer, &pos, 1)?;
            call_ret(
                lowerer,
                "zap_random_uniform",
                vec![rng, a, b],
                Ty::F64,
                true,
            )
        }
        "choice" => {
            let seq = Population::lower(lowerer, &args[0])?;
            let len = seq.len(lowerer)?;
            let index = call_ret(lowerer, "zap_random_index", vec![rng, len], Ty::I64, true).0;
            if seq.is_empty_tuple() {
                // zap_random_index(0) raises IndexError, including inside a try.
                (index, Ty::I64)
            } else {
                let value = seq.get(lowerer, index)?;
                (lowerer.box_if_value(value, seq.element), seq.element)
            }
        }
        "shuffle" => {
            let (list, ty) = lowerer.expr(&args[0].value)?;
            if let Some(owner) = FnLower::builtin_ref_owner(&ty) {
                lowerer.null_deref_guard(
                    list,
                    super::super::NullDerefSite::BuiltinLen,
                    None,
                    Some(owner),
                    args[0].span,
                );
            }
            call_void(lowerer, "zap_random_shuffle", vec![rng, list], true)
        }
        "randint" => {
            let pos = positional(args);
            let a = i64_req(lowerer, &pos, 0)?;
            let b = i64_req(lowerer, &pos, 1)?;
            call_ret(
                lowerer,
                "zap_random_randint",
                vec![rng, a, b],
                Ty::I64,
                true,
            )
        }
        "randrange" => {
            let pos = positional(args);
            let start = i64_req(lowerer, &pos, 0)?;
            let (stop, has_stop) = match args.get(1).map(|arg| &arg.value) {
                None | Some(ast::Expr::None(_)) => (lowerer.iconst(Ty::I64, 0), 0),
                Some(_) => (i64_req(lowerer, &pos, 1)?, 1),
            };
            let step = if pos.len() > 2 {
                i64_req(lowerer, &pos, 2)?
            } else {
                lowerer.iconst(Ty::I64, 1)
            };
            let has_stop = lowerer.iconst(Ty::I64, has_stop);
            call_ret(
                lowerer,
                "zap_random_randrange",
                vec![rng, start, stop, step, has_stop],
                Ty::I64,
                true,
            )
        }
        "getrandbits" | "randbytes" => {
            let count = i64_req(lowerer, &positional(args), 0)?;
            let (symbol, ty) = if method == "getrandbits" {
                ("zap_random_getrandbits", Ty::Bigint)
            } else {
                ("zap_random_randbytes", Ty::Bytes)
            };
            call_ret(lowerer, symbol, vec![rng, count], ty, true)
        }
        "sample" | "choices" => lower_sampling(lowerer, method, args, rng)?,
        _ => return lower_distribution(lowerer, method, args, rng),
    };
    Ok(Some(result))
}

fn lower_seed(lowerer: &mut FnLower, rng: Value, arg: Option<&ast::Arg>) -> Result<(), LowerError> {
    let Some(arg) = arg.filter(|a| !matches!(a.value, ast::Expr::None(_))) else {
        call_void(lowerer, "zap_random_seed_entropy", vec![rng], false);
        return Ok(());
    };
    let (value, ty) = lowerer.expr(&arg.value)?;
    let (symbol, seed) = match ty {
        Ty::Ptr | Ty::Bytes => ("zap_random_seed_buffer", value),
        Ty::ByteArray => {
            let bytes = call_ret(
                lowerer,
                "zap_bytearray_to_bytes",
                vec![value],
                Ty::Bytes,
                false,
            )
            .0;
            ("zap_random_seed_buffer", bytes)
        }
        Ty::Bigint => ("zap_random_seed_bigint", value),
        ty if ty.is_float() => ("zap_random_seed_f64", lowerer.coerce(value, ty, Ty::F64)),
        ty if ty.is_unsigned() => ("zap_random_seed_u64", lowerer.coerce(value, ty, Ty::U64)),
        _ => ("zap_random_seed", lowerer.coerce(value, ty, Ty::I64)),
    };
    call_void(lowerer, symbol, vec![rng, seed], false);
    Ok(())
}

pub(super) struct Population {
    value: Value,
    ty: Ty,
    pub(super) element: Ty,
    fixed_tuple: Option<(u32, usize)>,
    span: zapc_syntax::span::Span,
}

impl Population {
    pub(super) fn lower(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<Self, LowerError> {
        let (value, ty) = lowerer.expr(&arg.value)?;
        let mut fixed_tuple = None;
        let element = match ty {
            Ty::List(elem) | Ty::VarTuple(elem) | Ty::Deque(elem) => lowerer.elem_read_ty(elem),
            Ty::Bytes | Ty::ByteArray | Ty::Range => Ty::I64,
            Ty::Ptr => Ty::Ptr, // String draws return a one-code-point string.
            Ty::Array(dtype, 1) => super::support::array_scalar_ty(dtype),
            Ty::Struct(sid) => {
                if let Some(fields) = lowerer.plain_tuple_fields(sid) {
                    fixed_tuple = Some((sid, fields.len()));
                    fields.first().copied().unwrap_or(Ty::I64)
                } else {
                    lowerer
                        .ctx
                        .names
                        .get(sid as usize)
                        .and_then(|name| lowerer.sigs.get(&format!("{name}____getitem__")))
                        .map(|(_, ret)| *ret)
                        .ok_or_else(|| err("random expects an indexed sequence"))?
                }
            }
            _ => return Err(err("random expects an indexed sequence")),
        };
        Ok(Self {
            value,
            ty,
            element,
            fixed_tuple,
            span: arg.span,
        })
    }

    pub(super) fn is_empty_tuple(&self) -> bool {
        matches!(self.fixed_tuple, Some((_, 0)))
    }

    pub(super) fn len(&self, lowerer: &mut FnLower) -> Result<Value, LowerError> {
        Ok(lowerer.lower_len(self.value, self.ty, self.span, false)?.0)
    }

    pub(super) fn get(&self, lowerer: &mut FnLower, index: Value) -> Result<Value, LowerError> {
        if let Some((sid, len)) = self.fixed_tuple {
            return Ok(super::support::fixed_tuple_element(
                lowerer,
                self.value,
                sid,
                self.element,
                index,
                len,
            ));
        }
        let base_slot = lowerer.entry_alloca(self.ty);
        lowerer.store(base_slot, self.value);
        let base = format!("$random_population{base_slot}");
        lowerer.declare(&base, base_slot, self.ty);
        let index_slot = lowerer.entry_alloca(Ty::I64);
        lowerer.store(index_slot, index);
        let index = format!("$random_index{index_slot}");
        lowerer.declare(&index, index_slot, Ty::I64);
        let (value, ty) = lowerer.lower_index_get(
            &ast::Expr::Name(base, self.span),
            &ast::Expr::Name(index, self.span),
            self.span,
        )?;
        if self.ty == Ty::Ptr {
            return Ok(call_ret(lowerer, "zap_char_to_str", vec![value], Ty::Ptr, false).0);
        }
        Ok(lowerer.coerce(value, ty, self.element))
    }
}

fn lower_sampling(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
    rng: Value,
) -> Result<(Value, Ty), LowerError> {
    let population = Population::lower(lowerer, &args[0])?;
    let elem = match population.ty {
        Ty::List(elem) | Ty::VarTuple(elem) | Ty::Deque(elem) => elem,
        _ => super::super::list_elem_kind(population.element, &lowerer.ctx.nested)?,
    };
    let ty = Ty::List(elem);
    let pos = positional(args);
    let indices_ty = Ty::List(Elem::I64);
    let (indices, _) = if method == "sample" {
        let k = i64_req(lowerer, &pos, 1)?;
        let counts = match args.get(2).map(|a| &a.value) {
            None | Some(ast::Expr::None(_)) => module_generator(lowerer),
            Some(value) => lowerer.expr(value)?.0,
        };
        let len = population.len(lowerer)?;
        call_ret(
            lowerer,
            "zap_random_sample_indices",
            vec![rng, len, k, counts],
            indices_ty,
            true,
        )
    } else {
        let weights = args
            .iter()
            .enumerate()
            .skip(1)
            .take(2)
            .find(|(_, arg)| !matches!(arg.value, ast::Expr::None(_)));
        let (weights, cumulative, float) = match weights {
            Some((i, arg)) => {
                let (v, ty) = lowerer.expr(&arg.value)?;
                (v, i == 2, matches!(ty, Ty::List(Elem::F64)))
            }
            None => (module_generator(lowerer), false, false),
        };
        let k = if args.len() > 3 {
            i64_req(lowerer, &pos, 3)?
        } else {
            lowerer.iconst(Ty::I64, 1)
        };
        let cumulative = lowerer.iconst(Ty::I64, i64::from(cumulative));
        let float = lowerer.iconst(Ty::I64, i64::from(float));
        let len = population.len(lowerer)?;
        call_ret(
            lowerer,
            "zap_random_choices_indices",
            vec![rng, len, k, weights, cumulative, float],
            indices_ty,
            true,
        )
    };
    let (out, _) = call_ret(lowerer, "zap_list_new", vec![], ty, false);
    // A fixed empty tuple has no field to load. The runtime still validates
    // the requested sample size and any weights before we return an empty list.
    if !population.is_empty_tuple() {
        let push = format!("zap_list_push_{}", elem.val_suffix());
        lowerer.iterate_value(indices, indices_ty, |lowerer, index, _| {
            let selected = population.get(lowerer, index)?;
            let word = lowerer.coerce(selected, population.element, lowerer.elem_ty(elem));
            let word = lowerer.box_elem_for_store(word, lowerer.elem_ty(elem));
            call_void(lowerer, &push, vec![out, word], false);
            Ok(())
        })?;
    }
    Ok((out, ty))
}

fn lower_distribution(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
    rng: Value,
) -> Result<Option<(Value, Ty)>, LowerError> {
    let pos = positional(args);
    let mut params = vec![rng];
    let ty = match method {
        "triangular" => {
            params.push(f64_opt(lowerer, &pos, 0, 0.0)?);
            params.push(f64_opt(lowerer, &pos, 1, 1.0)?);
            let mode = pos.get(2).filter(|e| !matches!(e, ast::Expr::None(_)));
            let (mode, explicit) = if mode.is_some() {
                (f64_req(lowerer, &pos, 2)?, 1)
            } else {
                (lowerer.fconst(Ty::F64, 0.0), 0)
            };
            params.push(mode);
            params.push(lowerer.iconst(Ty::I64, explicit));
            Ty::F64
        }
        "gauss" | "normalvariate" => {
            params.push(f64_opt(lowerer, &pos, 0, 0.0)?);
            params.push(f64_opt(lowerer, &pos, 1, 1.0)?);
            Ty::F64
        }
        "expovariate" => {
            params.push(f64_opt(lowerer, &pos, 0, 1.0)?);
            Ty::F64
        }
        "paretovariate" => {
            params.push(f64_req(lowerer, &pos, 0)?);
            Ty::F64
        }
        "lognormvariate" | "gammavariate" | "betavariate" | "weibullvariate"
        | "vonmisesvariate" => {
            params.push(f64_req(lowerer, &pos, 0)?);
            params.push(f64_req(lowerer, &pos, 1)?);
            Ty::F64
        }
        "binomialvariate" => {
            params.push(if pos.is_empty() {
                lowerer.iconst(Ty::I64, 1)
            } else {
                i64_req(lowerer, &pos, 0)?
            });
            params.push(f64_opt(lowerer, &pos, 1, 0.5)?);
            Ty::I64
        }
        _ => return Ok(None),
    };
    let function = if method == "gauss" {
        "normalvariate"
    } else {
        method
    };
    Ok(Some(call_ret(
        lowerer,
        &format!("zap_random_{function}"),
        params,
        ty,
        true,
    )))
}
