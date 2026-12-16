//! `math` module — sema facet (ticket #98, D-0056; scalar additions #973,
//! D-0234; Python-parity epic #1769, subs #1770/#1771/#1774/#1775).
//!
//! Elementary functions over the numeric tower, backed by libm. The float
//! transcendentals infer their argument (widened to `f64` in lowering) and
//! return `f64`; the classification predicates (`isnan`/`isinf`/`isfinite`/
//! `isnormal`/`issubnormal`/`signbit`/`isclose`) return `bool`. The module
//! constants (`pi`/`e`/`tau`/`inf`/`nan`) are *attributes* (`math.pi`), not
//! calls, typed by [`const_ty`].
//!
//! Argument typing (#1770): every real-valued function now rejects a concretely
//! non-numeric argument (`str`, `list`, `tuple`, `complex`, `Optional`, …) with
//! a `ZAP4024` diagnostic, instead of silently passing a pointer / struct to a
//! `double` parameter. `bool` is accepted and converts to `0.0`/`1.0` (never
//! `-1.0`); `ldexp`'s exponent must be an integer. A numeric `array` (#505) is
//! typed `Unknown` here and is accepted only by the element-wise-mapped
//! functions — the others reject it in lowering (sema cannot tell an array from
//! an inference gap, both being `Unknown`).
//!
//! Integer math (#1771): `gcd`/`lcm`/`factorial`/`comb`/`perm`/`isqrt` operate
//! on the signed 64-bit domain. A `bigint` argument is rejected in sema (no
//! arbitrary-precision path; the fixed-width overflow policy of D-0234 stands);
//! an out-of-range `uint64`/`usize` is caught at runtime.
//!
//! Reductions (#1774): `fsum`/`prod`/`dist`/`sumprod` accept any iterable of
//! numbers (list, tuple, set, range, generator expression, …), with integer and
//! float elements mixed; `fsum`/`dist` return `float64`, `prod` is element-typed,
//! `sumprod` returns `float64` when either input has float elements. `prod`
//! takes a keyword-only `start` (default 1).
//!
//! Surface (#1775): `log(x, base)`, variadic `hypot(*coords)` / `gcd(*ints)` /
//! `lcm(*ints)`, optional `perm(n, k=None)` and `nextafter(x, y, steps=1)`, and
//! the new `ulp`/`fmax`/`fmin`/`isnormal`/`issubnormal`/`signbit`.
//!
//! `floor`/`ceil`/`trunc` keep returning `f64` (not `int` as in Python): the
//! scalar and the #505 array-mapped forms stay one type, and `int(math.floor(x))`
//! provides the integer when wanted (D-0234). Domain / range errors now *raise*
//! (ValueError / ArithmeticError), see decisions/stdlib/1773-math-domain-range.md.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, expect_argc_range, ModuleCheck, ModuleConst};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "math",
    check,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "math",
    const_ty,
};

/// Type of a `math` constant accessed as `math.<name>` (all `float64`).
fn const_ty(name: &str) -> Option<Ty> {
    match name {
        "pi" | "e" | "tau" | "inf" | "nan" => Some(Ty::Float64),
        _ => None,
    }
}

/// Whether a concrete type is a real number acceptable to a `math.*` float
/// function: the numeric scalars (every int width incl. `bigint`, the floats,
/// the untyped numeric literals) and `bool` (which converts to `0.0`/`1.0`).
/// `Unknown` is permissive (an inference gap), and a numeric `array` (#2291,
/// `Ty::Array(..)`, known-dtype leaf or decayed) is accepted because the `math.*`
/// functions broadcast element-wise over an array (#1770) — exactly as the
/// pre-#2291 loose (`Unknown`) array was accepted here. `complex`, `str`,
/// collections, `Optional`, structs, etc. are rejected.
fn is_real_scalar(t: &Ty) -> bool {
    matches!(
        t,
        Ty::Unknown
            | Ty::Array(..)
            | Ty::Bool
            | Ty::UntypedInt
            | Ty::UntypedFloat
            | Ty::Float64
            | Ty::Float32
    ) || t.is_int()
}

/// Infer and reject any concretely non-numeric argument (#1770). Used by the
/// real-valued functions (the trig / transcendental / classify set).
fn expect_real_args(checker: &mut Checker, method: &str, args: &[Arg]) {
    for a in args {
        let t = checker.infer(&a.value);
        if !is_real_scalar(&t) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "math.{method}() expects a real number, found {}",
                    t.display()
                ),
                expr_span(&a.value),
            );
        }
    }
}

/// Reject any keyword argument: the variadic functions (`gcd`/`lcm`/`hypot`) are
/// positional-only, as in CPython (#1775).
fn expect_positional_only(checker: &mut Checker, method: &str, args: &[Arg]) {
    for a in args {
        if a.name.is_some() {
            checker.error(
                ErrorCode::ZAP4023,
                format!("math.{method}() takes no keyword arguments (positional-only)"),
                expr_span(&a.value),
            );
        }
    }
}

/// Infer each integer-math argument and reject a non-integer or a `bigint`
/// (#1771: no arbitrary-precision path — the 64-bit domain only). `bool` is
/// accepted (Python treats it as `0`/`1`); `Unknown`/`UntypedInt` stay
/// permissive so inference gaps do not cascade.
fn expect_int_args(checker: &mut Checker, method: &str, args: &[Arg]) {
    for a in args {
        let t = checker.infer(&a.value);
        if matches!(t, Ty::Bigint) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "math.{method}() does not accept a bigint argument (it operates on the \
                     signed 64-bit integer domain)"
                ),
                expr_span(&a.value),
            );
        } else if !t.is_int() && !matches!(t, Ty::Unknown | Ty::Array(..) | Ty::Bool) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "math.{method}() expects integer argument(s), found {}",
                    t.display()
                ),
                expr_span(&a.value),
            );
        }
    }
}

/// Classification of an iterable argument's element type (#1774).
enum ElemClass {
    /// A real-number element (int or float) — the reduction can consume it.
    Real(Ty),
    /// An inference gap / deferred element (empty literal, genexpr) — permissive.
    Unknown,
    /// A concretely non-numeric element.
    NonNumeric(Ty),
    /// The argument is not an iterable at all.
    NotIterable,
}

/// Classify a reduction argument's type: the supported iterables are list, set,
/// variadic `tuple[T]`, fixed homogeneous `tuple`, `range`, and generator
/// expressions (and `Unknown`, e.g. an `array`). The element type is resolved to
/// `int`/`float64` where known. `str`/`bytes` and other non-iterables are
/// rejected, as are iterables of a non-numeric element.
fn classify_iterable(t: &Ty) -> ElemClass {
    let elem_of = |e: &Ty| -> ElemClass {
        if matches!(e, Ty::Unknown) {
            ElemClass::Unknown
        } else if is_real_scalar(e) {
            ElemClass::Real(e.clone())
        } else {
            ElemClass::NonNumeric(e.clone())
        }
    };
    match t {
        Ty::Unknown => ElemClass::Unknown,
        Ty::List(e) | Ty::Set(e) | Ty::VarTuple(e) => elem_of(e),
        Ty::Range => ElemClass::Real(Ty::Int64),
        Ty::Tuple(elems) => {
            if elems.is_empty() {
                ElemClass::Unknown
            } else if elems.iter().all(is_real_scalar) {
                // Homogeneous-enough coordinate tuple: float if any float, else int.
                if elems
                    .iter()
                    .any(|e| matches!(e, Ty::Float64 | Ty::Float32 | Ty::UntypedFloat))
                {
                    ElemClass::Real(Ty::Float64)
                } else {
                    ElemClass::Real(Ty::Int64)
                }
            } else {
                ElemClass::NonNumeric(elems[0].clone())
            }
        }
        Ty::Named(n, _) if n == "$genexpr" => ElemClass::Unknown,
        _ => ElemClass::NotIterable,
    }
}

/// Verify a reduction argument is an iterable of real numbers; report otherwise.
/// Returns the resolved element classification for element-typed reductions.
fn check_iterable_arg(checker: &mut Checker, method: &str, a: &Arg) -> ElemClass {
    let t = checker.infer(&a.value);
    let class = classify_iterable(&t);
    match &class {
        ElemClass::Real(_) | ElemClass::Unknown => {}
        ElemClass::NonNumeric(e) => checker.error(
            ErrorCode::ZAP4024,
            format!(
                "math.{method}() needs an iterable of real numbers, found an element of {}",
                e.display()
            ),
            expr_span(&a.value),
        ),
        ElemClass::NotIterable => checker.error(
            ErrorCode::ZAP4024,
            format!(
                "math.{method}() expects an iterable of numbers, found {}",
                t.display()
            ),
            expr_span(&a.value),
        ),
    }
    class
}

/// The element type `prod` yields for a classified iterable: `int` list -> int,
/// `float64` list -> float64, unknown/empty -> `int` (Python `prod([])` is `1`).
fn prod_result_ty(class: &ElemClass) -> Ty {
    match class {
        ElemClass::Real(e) => {
            if matches!(e, Ty::Float64 | Ty::Float32 | Ty::UntypedFloat) {
                Ty::Float64
            } else {
                Ty::Int64
            }
        }
        _ => Ty::Int64,
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // One real argument. For a scalar -> float64; for a numeric `array`
        // (#505) `math.<fn>` maps element-wise and yields an **array**, which
        // sema types loosely (`Unknown`). A concretely non-numeric argument is
        // rejected (#1770).
        "sqrt" | "exp" | "log2" | "log10" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan"
        | "floor" | "ceil" | "round" | "trunc" | "fabs" => {
            expect_argc(checker, "math", method, args, 1, span);
            let t = args.first().map(|a| checker.infer(&a.value));
            match t {
                Some(t)
                    if matches!(method, "floor" | "ceil" | "trunc") && checker.is_fraction(&t) =>
                {
                    Some(Ty::Bigint)
                }
                Some(Ty::Unknown) => Some(Ty::Unknown), // inference gap
                // A numeric `array` maps element-wise and yields an **array**
                // (#505, #2291): shape is preserved, so the result stays array-
                // typed (decayed `Array(None, _)`) — e.g. `math.sqrt(m).ndim` —
                // not a scalar `float64`. Being element-wise it PRESERVES RANK
                // (#2293). Matches the pre-#2291 loose (`Unknown`) result.
                Some(Ty::Array(_, r)) => Some(Ty::Array(None, r)),
                Some(t) => {
                    if !is_real_scalar(&t) {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!(
                                "math.{method}() expects a real number, found {}",
                                t.display()
                            ),
                            expr_span(&args[0].value),
                        );
                    }
                    Some(Ty::Float64)
                }
                None => Some(Ty::Float64),
            }
        }
        // `log(x)` (natural log, array-mapped) or `log(x, base)` (#1775).
        "log" => {
            expect_argc_range(checker, "math", method, args, 1, 2, span);
            if args.len() >= 2 {
                expect_real_args(checker, method, args);
                Some(Ty::Float64)
            } else {
                let t = args.first().map(|a| checker.infer(&a.value));
                match t {
                    Some(Ty::Unknown) => Some(Ty::Unknown),
                    // Array-mapped natural log yields an array (#2291), as above,
                    // preserving rank (#2293).
                    Some(Ty::Array(_, r)) => Some(Ty::Array(None, r)),
                    Some(t) => {
                        if !is_real_scalar(&t) {
                            checker.error(
                                ErrorCode::ZAP4024,
                                format!("math.log() expects a real number, found {}", t.display()),
                                expr_span(&args[0].value),
                            );
                        }
                        Some(Ty::Float64)
                    }
                    None => Some(Ty::Float64),
                }
            }
        }
        // #973 unary scalar `f64 -> f64`: angles, hyperbolics, accurate variants,
        // the special functions, and the new `ulp` (#1775). Scalar-only.
        "degrees" | "radians" | "sinh" | "cosh" | "tanh" | "asinh" | "acosh" | "atanh"
        | "expm1" | "log1p" | "exp2" | "cbrt" | "gamma" | "lgamma" | "erf" | "erfc" | "ulp" => {
            expect_argc(checker, "math", method, args, 1, span);
            expect_real_args(checker, method, args);
            Some(Ty::Float64)
        }
        // Two real arguments -> float64.
        "pow" | "atan2" | "fmod" | "copysign" | "remainder" | "fmax" | "fmin" => {
            expect_argc(checker, "math", method, args, 2, span);
            expect_real_args(checker, method, args);
            Some(Ty::Float64)
        }
        // `hypot(*coordinates)` -> float64 (#1775): 0 or more real arguments,
        // positional-only.
        "hypot" => {
            expect_positional_only(checker, method, args);
            expect_real_args(checker, method, args);
            Some(Ty::Float64)
        }
        // `ldexp(x, e)` -> float64: x is real; e must be an integer exponent
        // (a float exponent is rejected, #1770).
        "ldexp" => {
            expect_argc(checker, "math", method, args, 2, span);
            if let Some(a) = args.first() {
                let t = checker.infer(&a.value);
                if !is_real_scalar(&t) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!("math.ldexp() expects a real number, found {}", t.display()),
                        expr_span(&a.value),
                    );
                }
            }
            if let Some(a) = args.get(1) {
                let t = checker.infer(&a.value);
                if matches!(t, Ty::Bigint) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        "math.ldexp() exponent must fit the 64-bit integer domain".to_string(),
                        expr_span(&a.value),
                    );
                } else if !t.is_int() && !matches!(t, Ty::Unknown | Ty::Array(..) | Ty::Bool) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "math.ldexp() exponent must be an integer, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            Some(Ty::Float64)
        }
        // `nextafter(x, y, steps=1)` -> float64 (#1775): x, y real; steps integer.
        "nextafter" => {
            expect_argc_range(checker, "math", method, args, 2, 3, span);
            for a in args.iter().take(2) {
                let t = checker.infer(&a.value);
                if !is_real_scalar(&t) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "math.nextafter() expects a real number, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            if let Some(a) = args.get(2) {
                let t = checker.infer(&a.value);
                if !t.is_int() && !matches!(t, Ty::Unknown | Ty::Array(..) | Ty::Bool) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "math.nextafter() steps must be an integer, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            Some(Ty::Float64)
        }
        // `fma(x, y, z)` — the explicit fused multiply-add (#946, D-0196).
        "fma" => {
            expect_argc(checker, "math", method, args, 3, span);
            expect_real_args(checker, method, args);
            Some(Ty::Float64)
        }
        // One real argument -> bool (classify / sign).
        "isnan" | "isinf" | "isfinite" | "isnormal" | "issubnormal" | "signbit" => {
            expect_argc(checker, "math", method, args, 1, span);
            expect_real_args(checker, method, args);
            Some(Ty::Bool)
        }
        // `isclose(a, b, rel_tol=1e-9, abs_tol=0.0)` -> bool.
        "isclose" => {
            expect_argc_range(checker, "math", method, args, 2, 4, span);
            expect_real_args(checker, method, args);
            Some(Ty::Bool)
        }
        // Integer math -> int. `gcd`/`lcm` are variadic (0+ ints, positional-only);
        // `comb` takes 2, `perm` 1 or 2, `factorial`/`isqrt` 1.
        "gcd" | "lcm" => {
            expect_positional_only(checker, method, args);
            expect_int_args(checker, method, args);
            Some(Ty::Int64)
        }
        "comb" => {
            expect_argc(checker, "math", method, args, 2, span);
            expect_int_args(checker, method, args);
            Some(Ty::Int64)
        }
        "perm" => {
            expect_argc_range(checker, "math", method, args, 1, 2, span);
            expect_int_args(checker, method, args);
            Some(Ty::Int64)
        }
        "factorial" | "isqrt" => {
            expect_argc(checker, "math", method, args, 1, span);
            expect_int_args(checker, method, args);
            Some(Ty::Int64)
        }
        // `modf(x)` -> (frac, int_part); `frexp(x)` -> (mantissa, exponent).
        "modf" => {
            expect_argc(checker, "math", method, args, 1, span);
            expect_real_args(checker, method, args);
            Some(Ty::Tuple(vec![Ty::Float64, Ty::Float64]))
        }
        "frexp" => {
            expect_argc(checker, "math", method, args, 1, span);
            expect_real_args(checker, method, args);
            Some(Ty::Tuple(vec![Ty::Float64, Ty::Int64]))
        }
        // `prod(iterable, start=1)` -> element-typed (#1774). `start` is a
        // keyword-only trailing argument (seam-reordered): a real number.
        "prod" => {
            expect_argc_range(checker, "math", method, args, 1, 2, span);
            let class = args
                .first()
                .map(|a| check_iterable_arg(checker, method, a))
                .unwrap_or(ElemClass::Unknown);
            if let Some(a) = args.get(1) {
                let t = checker.infer(&a.value);
                if !is_real_scalar(&t) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "math.prod() start must be a real number, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            // A float `start` promotes an integer product to float.
            let mut ret = prod_result_ty(&class);
            if let Some(a) = args.get(1) {
                let t = checker.infer(&a.value);
                if matches!(t, Ty::Float64 | Ty::Float32 | Ty::UntypedFloat) {
                    ret = Ty::Float64;
                }
            }
            Some(ret)
        }
        // `sumprod(p, q)` -> float64 when either input has float elements, else
        // int (both iterables of real numbers, #1774).
        "sumprod" => {
            expect_argc(checker, "math", method, args, 2, span);
            let mut any_float = false;
            let mut all_int = true;
            for a in args {
                match check_iterable_arg(checker, method, a) {
                    ElemClass::Real(e) => {
                        if matches!(e, Ty::Float64 | Ty::Float32 | Ty::UntypedFloat) {
                            any_float = true;
                            all_int = false;
                        }
                    }
                    _ => all_int = false,
                }
            }
            Some(if any_float {
                Ty::Float64
            } else if all_int {
                Ty::Int64
            } else {
                Ty::Float64
            })
        }
        // Float reductions: an iterable of real numbers -> float64 (`fsum`), or
        // two of them (`dist`).
        "fsum" => {
            expect_argc(checker, "math", method, args, 1, span);
            if let Some(a) = args.first() {
                check_iterable_arg(checker, method, a);
            }
            Some(Ty::Float64)
        }
        "dist" => {
            expect_argc(checker, "math", method, args, 2, span);
            for a in args {
                check_iterable_arg(checker, method, a);
            }
            Some(Ty::Float64)
        }
        _ => None,
    }
}
