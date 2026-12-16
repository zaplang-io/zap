//! `random` module — sema facet (ticket #98, D-0056; NumPy `Generator`
//! #930/#931, D-0189).
//!
//! Two coexisting surfaces under one module:
//!   * The pre-existing module-level xoshiro256** generator (Python `random`):
//!     `seed(n)`, `random()`, `uniform(a, b)`, `randint(a, b)`, `choice(seq)`,
//!     `shuffle(seq)`. A "sequence" is a `list[T]`.
//!   * A NumPy-compatible, **bit-exact** PCG64 array `Generator` (D-0189):
//!     `default_rng(seed)` -> an opaque handle; the draw methods take the handle
//!     as their first argument and reproduce `numpy.random.default_rng(seed)`'s
//!     stream value-for-value. A trailing `size=` keyword turns a scalar draw
//!     into an array (int or shape-tuple); without it the draw is a scalar.
//!
//! The NumPy overloads dispatch only on their opaque Generator handle. Arrays
//! use the existing loosely typed array surface; lowering supplies the dtype.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::seam_sigs::{
    random_generator_option, random_has_generator_overload, seam_method_params,
};
use zapc_syntax::span::Span;

use super::{check_seam_arity, expect_argc, ModuleCheck};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "random",
    check,
};

fn generator_ty() -> Ty {
    Ty::Named("$random_generator".into(), vec![])
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        "Random" => {
            check_seed(checker, method, args, span);
            return Some(Ty::Named("$random_instance".into(), vec![]));
        }
        "SystemRandom" => {
            expect_argc(checker, "random", method, args, 0, span);
            return Some(Ty::Named("$random_system".into(), vec![]));
        }
        "default_rng" => {
            check_seam_arity(checker, "random", method, args.len(), 0, 1, span);
            for arg in args
                .iter()
                .filter(|arg| !matches!(arg.value, zapc_syntax::ast::Expr::None(_)))
            {
                require_type(checker, method, arg, fits_i64, "an integer that fits int64");
            }
            return Some(generator_ty());
        }
        _ => {}
    }
    // Route to the NumPy `Generator` surface for its own method names, or for an
    // overloaded name whose first argument is a `Generator` handle.
    let overloaded = random_has_generator_overload(method);
    if let Some(params) = seam_method_params("random.Generator", method) {
        if !overloaded
            || args.first().is_some_and(|arg| {
                arg.name.is_none() && checker.infer(&arg.value) == generator_ty()
            })
        {
            return check_numpy(checker, method, params, args, span);
        }
    }
    let bound;
    let args = if overloaded {
        let params = seam_method_params("random", method).expect("registered overload");
        bound = super::bind_seam_args(checker, "random", method, params, args, span, false);
        &bound
    } else {
        args
    };
    check_python(checker, method, args, span)
}

pub(crate) fn is_random_instance(ty: &Ty) -> bool {
    matches!(ty, Ty::Named(name, _) if matches!(name.as_str(), "$random_instance" | "$random_system"))
}

pub(crate) fn is_opaque_handle(ty: &Ty) -> bool {
    is_random_instance(ty)
        || matches!(ty, Ty::Named(name, _) if matches!(name.as_str(), "$random_generator" | "$random_state"))
}

pub(crate) fn check_random_method(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    span: Span,
) -> Ty {
    if let Some(params) = seam_method_params("random", method) {
        if !matches!(method, "default_rng" | "Random" | "SystemRandom") {
            let args = super::bind_seam_args(checker, "random", method, params, args, span, false);
            if let Some(ty) = check_python(checker, method, &args, span) {
                return ty;
            }
        }
    }
    for arg in args {
        checker.infer(&arg.value);
    }
    checker.error(
        ErrorCode::ZAP4080,
        format!("random generator has no method '{method}'"),
        span,
    );
    Ty::Unknown
}

fn check_python(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        "seed" => {
            check_seed(checker, method, args, span);
            Some(Ty::Unit)
        }
        "getstate" => {
            expect_argc(checker, "random", method, args, 0, span);
            Some(state_ty())
        }
        "setstate" => {
            check_seam_arity(checker, "random", method, args.len(), 1, 1, span);
            for arg in args {
                require_type(
                    checker,
                    method,
                    arg,
                    |ty| *ty == state_ty(),
                    "a random state snapshot",
                );
            }
            Some(Ty::Unit)
        }
        // random.random() -> float64 in [0, 1).
        "random" => {
            expect_argc(checker, "random", "random", args, 0, span);
            Some(Ty::Float64)
        }
        // random.uniform(a, b) -> float64 in [a, b].
        "uniform" => {
            check_seam_arity(checker, "random", "uniform", args.len(), 2, 2, span);
            for arg in args {
                require_type(checker, "uniform", arg, is_real, "a real number");
            }
            Some(Ty::Float64)
        }
        // random.randint(a, b) -> int64 in [a, b] (both endpoints inclusive).
        "randint" => {
            check_seam_arity(checker, "random", "randint", args.len(), 2, 2, span);
            for arg in args {
                require_type(
                    checker,
                    "randint",
                    arg,
                    fits_i64,
                    "an integer that fits int64",
                );
            }
            Some(Ty::Int64)
        }
        "randrange" | "getrandbits" | "randbytes" => {
            let max = if method == "randrange" { 3 } else { 1 };
            check_seam_arity(checker, "random", method, args.len(), 1, max, span);
            for (i, arg) in args.iter().enumerate() {
                if method == "randrange"
                    && i == 1
                    && matches!(arg.value, zapc_syntax::ast::Expr::None(_))
                {
                    continue;
                }
                require_type(checker, method, arg, fits_i64, "an integer that fits int64");
            }
            Some(match method {
                "getrandbits" => Ty::Bigint,
                "randbytes" => Ty::Bytes,
                _ => Ty::Int64,
            })
        }
        "choice" => {
            expect_argc(checker, "random", method, args, 1, span);
            Some(
                args.first()
                    .map_or(Ty::Unknown, |arg| sequence_element(checker, method, arg)),
            )
        }
        "sample" | "choices" => Some(check_sampling(checker, method, args, span)),
        // random.shuffle(seq): permute the list in place.
        "shuffle" => {
            require_list(checker, "shuffle", args, span);
            Some(Ty::Unit)
        }
        _ => check_distribution(checker, method, args, span),
    }
}

fn check_distribution(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    let (min, max) = match method {
        "triangular" => (0, 3),
        "gauss" | "normalvariate" | "binomialvariate" => (0, 2),
        "expovariate" => (0, 1),
        "paretovariate" => (1, 1),
        "lognormvariate" | "gammavariate" | "betavariate" | "weibullvariate"
        | "vonmisesvariate" => (2, 2),
        _ => return None,
    };
    check_seam_arity(checker, "random", method, args.len(), min, max, span);
    for (i, arg) in args.iter().enumerate() {
        if method == "binomialvariate" && i == 0 {
            require_type(checker, method, arg, fits_i64, "an integer trial count");
        } else if !(method == "triangular"
            && i == 2
            && matches!(arg.value, zapc_syntax::ast::Expr::None(_)))
        {
            require_type(checker, method, arg, is_real, "a real number");
        }
    }
    Some(if method == "binomialvariate" {
        Ty::Int64
    } else {
        Ty::Float64
    })
}

fn check_sampling(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Ty {
    use zapc_syntax::ast::Expr;
    let sample = method == "sample";
    let (min, max) = if sample { (2, 3) } else { (1, 4) };
    check_seam_arity(checker, "random", method, args.len(), min, max, span);
    let result = if let Some(population) = args.first() {
        let element = sequence_element(checker, method, population);
        if matches!(
            element,
            Ty::Uint8
                | Ty::Uint16
                | Ty::Uint32
                | Ty::Uint64
                | Ty::Usize
                | Ty::Float32
                | Ty::CPtr(_)
                | Ty::CStr
        ) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "random.{method} cannot return a list of {}",
                    element.display()
                ),
                population.span,
            );
        }
        let list = Ty::List(Box::new(element));
        checker.check_numeric_container_value(&list, population.span);
        list
    } else {
        Ty::Unknown
    };
    let k_slot = if sample { 1 } else { 3 };
    for (i, arg) in args.iter().enumerate().skip(1) {
        if i == k_slot {
            require_type(checker, method, arg, fits_i64, "an integer sample size");
        } else if !matches!(arg.value, Expr::None(_)) {
            require_type(
                checker,
                method,
                arg,
                |ty| {
                    matches!(ty, Ty::List(elem) if fits_i64(elem) ||
                    (!sample && matches!(**elem, Ty::Float64 | Ty::Float32 | Ty::UntypedFloat)))
                },
                if sample {
                    "a list of integer counts"
                } else {
                    "a list of real weights"
                },
            );
        }
    }
    if !sample
        && args
            .get(1..=2)
            .is_some_and(|pair| pair.iter().all(|a| !matches!(a.value, Expr::None(_))))
    {
        checker.error(
            ErrorCode::ZAP4024,
            "random.choices accepts either weights or cum_weights",
            args[2].span,
        );
    }
    result
}

fn state_ty() -> Ty {
    Ty::Named("$random_state".into(), vec![])
}

fn check_seed(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    check_seam_arity(checker, "random", method, args.len(), 0, 1, span);
    for arg in args {
        if matches!(arg.value, zapc_syntax::ast::Expr::None(_)) {
            continue;
        }
        require_type(
            checker,
            method,
            arg,
            |ty| {
                ty.is_int()
                    || matches!(
                        ty,
                        Ty::Bool
                            | Ty::Str
                            | Ty::Bytes
                            | Ty::ByteArray
                            | Ty::Float64
                            | Ty::Float32
                            | Ty::UntypedFloat
                    )
            },
            "None, an integer, float, str, bytes, or bytearray",
        );
    }
}

/// Whether the call carries a `size=` keyword (array form) vs a scalar draw.
fn has_size(args: &[Arg]) -> bool {
    args.iter().any(|a| {
        a.name.as_deref() == Some("size") && !matches!(a.value, zapc_syntax::ast::Expr::None(_))
    })
}

/// The NumPy `Generator` surface. Infers every argument (type-checking them),
/// enforces the positional arity, and returns the scalar element type for a
/// scalar draw or `Ty::Unknown` (a loosely-typed array) when `size=` is present.
fn check_numpy(
    checker: &mut Checker,
    method: &str,
    params: &[&str],
    args: &[Arg],
    span: Span,
) -> Option<Ty> {
    let mut operands = Vec::new();
    let mut options = std::collections::HashSet::new();
    for arg in args {
        match arg.name.as_deref() {
            Some(name) if random_generator_option(method, name) => {
                if !options.insert(name) {
                    checker.error(
                        ErrorCode::ZAP4023,
                        format!("random.{method} got multiple values for '{name}'"),
                        arg.span,
                    );
                }
                if matches!(name, "size" | "p")
                    && matches!(arg.value, zapc_syntax::ast::Expr::None(_))
                {
                    continue;
                }
                match name {
                    "size" => require_type(
                        checker,
                        method,
                        arg,
                        |t| {
                            fits_i64(t)
                                || matches!(t, Ty::Tuple(items) if items.iter().all(fits_i64))
                        },
                        "an integer or a shape tuple",
                    ),
                    "p" => require_type(
                        checker,
                        method,
                        arg,
                        |t| matches!(t, Ty::Array(..)),
                        "an array",
                    ),
                    _ => require_type(checker, method, arg, fits_i64, "a boolean or integer"),
                }
            }
            Some("g") => {
                checker.error(
                    ErrorCode::ZAP4023,
                    "pass the Generator positionally",
                    arg.span,
                );
                checker.infer(&arg.value);
            }
            _ => operands.push(arg.clone()),
        }
    }
    let operands = super::bind_seam_args(
        checker,
        "random.Generator",
        method,
        params,
        &operands,
        span,
        false,
    );
    let positional = operands.len();
    // (min, max) positional arity; `size=`/`replace=`/`p=`/`endpoint=` are kw.
    let (min, max, scalar): (usize, usize, Ty) = match method {
        "random" => (1, 1, Ty::Float64),
        "standard_normal" => (1, 1, Ty::Float64),
        "standard_exponential" => (1, 1, Ty::Float64),
        "uniform" => (3, 3, Ty::Float64),
        "normal" => (1, 3, Ty::Float64),
        "exponential" => (1, 2, Ty::Float64),
        "standard_gamma" => (2, 2, Ty::Float64),
        "gamma" => (2, 3, Ty::Float64),
        "beta" => (3, 3, Ty::Float64),
        "integers" => (3, 3, Ty::Int64),
        "poisson" => (1, 2, Ty::Int64),
        "binomial" => (3, 3, Ty::Int64),
        // choice(g, a): `a` is an int population -> int64 index/indices.
        "choice" => (2, 2, Ty::Int64),
        // shuffle(g, arr): in place, no value.
        "shuffle" => (2, 2, Ty::Unit),
        // permutation(g, x): x is an int or an array -> a new array.
        "permutation" => (2, 2, Ty::Unknown),
        _ => return None,
    };
    if positional < min || positional > max {
        let want = if min == max {
            format!("{min}")
        } else {
            format!("{min}..{max}")
        };
        checker.error(
            ErrorCode::ZAP4025,
            format!("random.{method}() takes {want} positional argument(s), found {positional}"),
            span,
        );
    }
    check_numpy_types(checker, method, &operands);
    // default_rng / shuffle / permutation have a fixed result; the draws return
    // their scalar element type, or a (loosely-typed) array when `size=` is set.
    let result = match method {
        "shuffle" => Ty::Unit,
        "permutation" => Ty::Unknown,
        _ if has_size(args) => Ty::Unknown,
        _ => scalar,
    };
    Some(result)
}

/// The signed machine ABI can accept signed integers, booleans, and unsigned
/// widths whose complete range fits int64. Wider bounds need an explicit cast.
fn fits_i64(ty: &Ty) -> bool {
    ty.is_signed_int()
        || matches!(
            ty,
            Ty::UntypedInt | Ty::Bool | Ty::Uint8 | Ty::Uint16 | Ty::Uint32
        )
}

fn is_real(ty: &Ty) -> bool {
    matches!(ty, Ty::Bool) || (ty.is_numeric() && !matches!(ty, Ty::Complex))
}

fn require_type(
    checker: &mut Checker,
    method: &str,
    arg: &Arg,
    accepts: impl FnOnce(&Ty) -> bool,
    expected: &str,
) {
    let ty = checker.infer(&arg.value);
    if matches!(arg.value, zapc_syntax::ast::Expr::None(_)) || (ty != Ty::Unknown && !accepts(&ty))
    {
        checker.error(
            ErrorCode::ZAP4024,
            format!("random.{method} expects {expected}, found {}", ty.display()),
            expr_span(&arg.value),
        );
    }
}

fn check_numpy_types(checker: &mut Checker, method: &str, args: &[Arg]) {
    for (i, arg) in args.iter().filter(|a| a.name.is_none()).enumerate() {
        match (method, i) {
            ("integers" | "binomial" | "choice", 1) | ("integers", 2) => {
                require_type(checker, method, arg, fits_i64, "an integer that fits int64");
            }
            (_, 0) => require_type(
                checker,
                method,
                arg,
                |t| *t == generator_ty(),
                "a Generator",
            ),
            (
                "uniform" | "normal" | "exponential" | "standard_gamma" | "gamma" | "beta"
                | "poisson",
                1..=2,
            )
            | ("binomial", 2) => require_type(checker, method, arg, is_real, "a real number"),
            ("permutation", 1) => require_type(
                checker,
                method,
                arg,
                |t| fits_i64(t) || matches!(t, Ty::Array(..)),
                "an integer or array",
            ),
            ("shuffle", 1) => {
                require_type(
                    checker,
                    method,
                    arg,
                    |t| matches!(t, Ty::Array(..)),
                    "an array",
                );
            }
            _ => {
                checker.infer(&arg.value);
            }
        }
    }
    for arg in args.iter().filter(|a| a.name.is_some()) {
        checker.infer(&arg.value);
    }
}

fn sequence_element(checker: &mut Checker, method: &str, arg: &Arg) -> Ty {
    let ty = checker.infer(&arg.value);
    let element = match &ty {
        Ty::List(elem) | Ty::VarTuple(elem) | Ty::Deque(elem) => Some((**elem).clone()),
        Ty::Str => Some(Ty::Str),
        Ty::Bytes | Ty::ByteArray | Ty::Range => Some(Ty::Int64),
        Ty::Array(Some(dtype), Some(1)) => Some(crate::dtype_scalar_ty(*dtype)),
        Ty::Unknown if !matches!(arg.value, zapc_syntax::ast::Expr::None(_)) => Some(Ty::Unknown),
        // Give an empty fixed tuple a stable element type for empty results.
        Ty::Tuple(fields) if fields.is_empty() => Some(Ty::Int64),
        Ty::Tuple(fields) => fields
            .first()
            .filter(|first| fields.iter().all(|field| field == *first))
            .cloned(),
        _ => super::indexed_struct_element(checker, &ty),
    };
    if let Some(element) = element {
        return element;
    }
    checker.error(
        ErrorCode::ZAP4024,
        format!(
            "random.{method} expects an indexed sequence with one element type, found {}",
            ty.display()
        ),
        expr_span(&arg.value),
    );
    Ty::Unknown
}

/// Require a single `list[T]` argument, returning its element type `T` (or
/// `Unknown` on error). Used by the in-place Python shuffle.
fn require_list(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Ty {
    if args.len() != 1 {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "random.{method}(seq) takes 1 argument, found {}",
                args.len()
            ),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return Ty::Unknown;
    }
    match checker.infer(&args[0].value) {
        Ty::List(elem) => *elem,
        Ty::Unknown if !matches!(args[0].value, zapc_syntax::ast::Expr::None(_)) => Ty::Unknown,
        other => {
            checker.error(
                ErrorCode::ZAP4024,
                format!("random.{method} expects a list, found {}", other.display()),
                expr_span(&args[0].value),
            );
            Ty::Unknown
        }
    }
}
