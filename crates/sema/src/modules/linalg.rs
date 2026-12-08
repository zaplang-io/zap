//! `linalg` module — sema facet (#926, D-0183).
//!
//! Linear algebra over numeric arrays, LAPACK-backed (the #912 acceleration
//! seam). Surface, grown across slices:
//!   solve / inv / det (#926); cholesky / qr / svd (#927, decompositions);
//!   eigvals / eigh / eigvalsh / lstsq / norm / pinv / matrix_power (#928).
//! `eigvals` returns an `array[complex]` and `eig` returns `(w, v)` (complex
//! eigenvalues + eigenvector matrix, #928-eig); qr/svd/eigh/lstsq return tuples;
//! `norm` returns an `f64` and takes an optional `ord`.
//!
//! Argument typing (#2133): a `linalg` matrix operand must be a numeric
//! **array** — a concretely non-array argument (`int`, `str`, `dict`, `list`, a
//! `complex` scalar, …) is rejected here with a spanned `ZAP4024`, instead of
//! being handed to the runtime and blind-cast to `ZapArray *` (a memory-safety
//! hole). `Ty::Unknown` stays permissive (an inference gap, as everywhere in the
//! array surface). `matrix_power`'s exponent must be a fixed-width integer (not
//! a float or a `bigint`); `norm`'s `ord` must be numeric or `None` (a string
//! order such as `"fro"` arrives with #2146). Mirrors #1770 for `math`.
//!
//! Arrays are otherwise typed loosely (`Ty::Unknown` or `Ty::Array`) in sema, as
//! the rest of the array surface is, so operands are shape-checked at the runtime
//! (squareness / alignment / rank), which raises a catchable `linalg.LinAlgError`
//! (⊂ `ValueError`, #2139) on a bad shape or a singular matrix. Results are
//! computed in f64 (f32-precision policy: #2142).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "linalg",
    check,
};

/// Whether a concrete type can be a `linalg` array operand. A known numeric
/// `array` (any dtype, any rank — complex is rejected later, at lowering, #2134)
/// qualifies; `Ty::Unknown` is permissive (an inference gap — sema cannot tell a
/// loosely-typed array from a true gap, both being `Unknown`, and the rest of
/// the array surface treats `Unknown` as an array). Every concrete non-array
/// scalar / collection / `Optional` / struct is rejected.
fn is_array_operand(t: &Ty) -> bool {
    matches!(t, Ty::Unknown | Ty::Array(..))
}

/// Infer the argument at `args[pos]` (if present) and reject it with a spanned
/// `ZAP4024` when it is concretely not an array (#2133). The matrix operands of
/// every `linalg` function go through here.
fn expect_array_operand(checker: &mut Checker, method: &str, args: &[Arg], pos: usize, name: &str) {
    if let Some(a) = args.get(pos) {
        let t = checker.infer(&a.value);
        if !is_array_operand(&t) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "linalg.{method}() expects a numeric array for '{name}', found {}",
                    t.display()
                ),
                expr_span(&a.value),
            );
        }
    }
}

/// Whether a type is an acceptable numeric scalar (int/float/bool/untyped),
/// used by `norm`'s `ord`, `lstsq`/`pinv`'s `rcond`/`rtol`.
fn is_numeric_scalar(t: &Ty) -> bool {
    matches!(
        t,
        Ty::Unknown
            | Ty::Optional(_)
            | Ty::Bool
            | Ty::UntypedInt
            | Ty::UntypedFloat
            | Ty::Float64
            | Ty::Float32
    ) || t.is_int()
}

/// Type-check a `norm` `ord`: numeric, `None`, or a string order (#2146). A
/// string *literal* must be `"fro"` or `"nuc"`; a runtime string is accepted
/// (the runtime validates it). A non-numeric, non-string value is rejected.
fn expect_norm_ord(checker: &mut Checker, method: &str, arg: Option<&Arg>) {
    if let Some(a) = arg {
        if let zapc_syntax::ast::Expr::Str { value, .. } = &a.value {
            if !matches!(value.as_str(), "fro" | "nuc") {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!("linalg.{method}(): a string ord must be \"fro\" or \"nuc\""),
                    expr_span(&a.value),
                );
            }
            return;
        }
        let t = checker.infer(&a.value);
        if !is_numeric_scalar(&t) && !matches!(t, Ty::Str) && !is_none_literal(&a.value) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "linalg.{method}() expects a numeric ord, \"fro\"/\"nuc\", or None, found {}",
                    t.display()
                ),
                expr_span(&a.value),
            );
        }
    }
}

/// Type-check an optional numeric-or-`None` keyword argument (`rcond`/`rtol`),
/// rejecting a concretely non-numeric, non-`None` value with `ZAP4024` (#2137).
fn expect_numeric_or_none(checker: &mut Checker, method: &str, name: &str, arg: Option<&Arg>) {
    if let Some(a) = arg {
        let t = checker.infer(&a.value);
        if !is_numeric_scalar(&t) && !is_none_literal(&a.value) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "linalg.{method}() expects a numeric '{name}' or None, found {}",
                    t.display()
                ),
                expr_span(&a.value),
            );
        }
    }
}

/// Type-check an optional bool keyword argument (`upper`/`full_matrices`/
/// `compute_uv`/`hermitian`), rejecting a concretely non-bool value (#2144).
fn expect_bool_arg(checker: &mut Checker, method: &str, name: &str, arg: Option<&Arg>) {
    if let Some(a) = arg {
        let t = checker.infer(&a.value);
        if !matches!(t, Ty::Unknown | Ty::Bool) && !is_none_literal(&a.value) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "linalg.{method}() expects a bool '{name}', found {}",
                    t.display()
                ),
                expr_span(&a.value),
            );
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // `norm` has an optional trailing `ord`: `norm(a)` or `norm(a, ord)` (#928).
    // norm(x, ord=None, axis=None, keepdims=False) (#2133/#2146); vector_norm
    // and matrix_norm share the ord/axis typing.
    if matches!(method, "norm" | "vector_norm" | "matrix_norm") {
        let max = if method == "matrix_norm" { 3 } else { 4 };
        super::expect_argc_range(checker, "linalg", method, args, 1, max, span);
        expect_array_operand(checker, method, args, 0, "x");
        // ord position differs per function: norm/matrix_norm -> arg 1;
        // vector_norm -> arg 3 (after axis, keepdims). axis/keepdims positions:
        // norm (2,3); vector_norm (1,2); matrix_norm (-, 2).
        let (ord_i, axis_i, keep_i): (usize, Option<usize>, Option<usize>) = match method {
            "norm" => (1, Some(2), Some(3)),
            "vector_norm" => (3, Some(1), Some(2)),
            _ => (1, None, Some(2)), // matrix_norm
        };
        expect_norm_ord(checker, method, args.get(ord_i));
        if let Some(ki) = keep_i {
            expect_bool_arg(checker, method, "keepdims", args.get(ki));
        }
        // Result is `f64` with no axis, an array when `axis` is given (#2146).
        // matrix_norm keeps its matrix result (f64, or an array with keepdims).
        let has_axis = axis_i
            .and_then(|i| args.get(i))
            .is_some_and(|a| !is_none_literal(&a.value));
        let has_keep = keep_i
            .and_then(|i| args.get(i))
            .is_some_and(|a| matches!(&a.value, zapc_syntax::ast::Expr::Bool(true, _)));
        return Some(if has_axis || has_keep {
            Ty::Unknown
        } else {
            Ty::Float64
        });
    }
    // `lstsq(a, b, rcond=None)` (#2137): optional rank cutoff. Default (None)
    // uses NumPy 2.0's `eps * max(M, N) * σ_max`.
    if method == "lstsq" {
        super::expect_argc_range(checker, "linalg", method, args, 2, 3, span);
        expect_array_operand(checker, method, args, 0, "a");
        expect_array_operand(checker, method, args, 1, "b");
        expect_numeric_or_none(checker, method, "rcond", args.get(2));
        return Some(Ty::Tuple(vec![
            Ty::Unknown,
            Ty::Unknown,
            Ty::Int64,
            Ty::Unknown,
        ]));
    }
    // `pinv(a, rcond=1e-15, rtol=None, hermitian=False)` (#2137).
    if method == "pinv" {
        super::expect_argc_range(checker, "linalg", method, args, 1, 4, span);
        expect_array_operand(checker, method, args, 0, "a");
        expect_numeric_or_none(checker, method, "rcond", args.get(1));
        expect_numeric_or_none(checker, method, "rtol", args.get(2));
        if let Some(a) = args.get(3) {
            let t = checker.infer(&a.value);
            if !matches!(t, Ty::Unknown | Ty::Bool) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "linalg.pinv() expects a bool 'hermitian', found {}",
                        t.display()
                    ),
                    expr_span(&a.value),
                );
            }
        }
        return Some(Ty::Unknown);
    }
    // #2148: slogdet / svdvals / matrix_rank / cond / trace / diagonal.
    if method == "slogdet" {
        super::expect_argc(checker, "linalg", method, args, 1, span);
        expect_array_operand(checker, method, args, 0, "a");
        return Some(Ty::Tuple(vec![Ty::Float64, Ty::Float64]));
    }
    if method == "svdvals" {
        super::expect_argc(checker, "linalg", method, args, 1, span);
        expect_array_operand(checker, method, args, 0, "x");
        return Some(Ty::Unknown); // 1-D array[f64]
    }
    if method == "matrix_rank" {
        super::expect_argc_range(checker, "linalg", method, args, 1, 4, span);
        expect_array_operand(checker, method, args, 0, "A");
        expect_numeric_or_none(checker, method, "tol", args.get(1));
        if let Some(a) = args.get(2) {
            let t = checker.infer(&a.value);
            if !matches!(t, Ty::Unknown | Ty::Bool) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "linalg.matrix_rank() expects a bool 'hermitian', found {}",
                        t.display()
                    ),
                    expr_span(&a.value),
                );
            }
        }
        expect_numeric_or_none(checker, method, "rtol", args.get(3));
        return Some(Ty::Int64);
    }
    if method == "cond" {
        super::expect_argc_range(checker, "linalg", method, args, 1, 2, span);
        expect_array_operand(checker, method, args, 0, "x");
        expect_numeric_or_none(checker, method, "p", args.get(1));
        return Some(Ty::Float64);
    }
    if matches!(method, "trace" | "diagonal") {
        super::expect_argc_range(checker, "linalg", method, args, 1, 2, span);
        expect_array_operand(checker, method, args, 0, "x");
        if let Some(a) = args.get(1) {
            let t = checker.infer(&a.value);
            let ok = matches!(t, Ty::Unknown | Ty::Bool | Ty::UntypedInt) || t.is_int();
            if !ok {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "linalg.{method}() expects an integer 'offset', found {}",
                        t.display()
                    ),
                    expr_span(&a.value),
                );
            }
        }
        // `trace` is a scalar (dtype refined in lowering); `diagonal` a 1-D array.
        return Some(Ty::Unknown);
    }
    // #2144: cholesky(upper=), svd(full_matrices=, compute_uv=, hermitian=),
    // eigh/eigvalsh(UPLO=).
    if method == "cholesky" {
        super::expect_argc_range(checker, "linalg", method, args, 1, 2, span);
        expect_array_operand(checker, method, args, 0, "a");
        expect_bool_arg(checker, method, "upper", args.get(1));
        return Some(Ty::Unknown);
    }
    if method == "svd" {
        use zapc_syntax::ast::Expr;
        super::expect_argc_range(checker, "linalg", method, args, 1, 4, span);
        expect_array_operand(checker, method, args, 0, "a");
        expect_bool_arg(checker, method, "full_matrices", args.get(1));
        // compute_uv changes the number of outputs, which a static result type
        // cannot do from a runtime value; and values-only SVD already has a
        // function. So `compute_uv=False` is a recorded rejection pointing at
        // `linalg.svdvals` (#2144). `compute_uv=True` / absent is the normal
        // (U, S, Vt) tuple.
        if let Some(a) = args.get(2) {
            match &a.value {
                Expr::Bool(true, _) | Expr::None(_) => {}
                Expr::Bool(false, _) => checker.error(
                    ErrorCode::ZAP4024,
                    "linalg.svd(compute_uv=False) is not supported; use linalg.svdvals(x) for the \
                     singular values only"
                        .to_string(),
                    expr_span(&a.value),
                ),
                _ => checker.error(
                    ErrorCode::ZAP4024,
                    "linalg.svd: compute_uv must be a literal True or False".to_string(),
                    expr_span(&a.value),
                ),
            }
        }
        // hermitian=True (the symmetric fast path) is deferred — use eigh-based
        // decomposition; recorded in the ADR (#2144).
        if let Some(a) = args.get(3) {
            match &a.value {
                Expr::Bool(false, _) | Expr::None(_) => {}
                Expr::Bool(true, _) => checker.error(
                    ErrorCode::ZAP4024,
                    "linalg.svd(hermitian=True) is not yet supported; use linalg.eigh for a \
                     symmetric matrix"
                        .to_string(),
                    expr_span(&a.value),
                ),
                _ => checker.error(
                    ErrorCode::ZAP4024,
                    "linalg.svd: hermitian must be a literal True or False".to_string(),
                    expr_span(&a.value),
                ),
            }
        }
        return Some(Ty::Tuple(vec![Ty::Unknown, Ty::Unknown, Ty::Unknown]));
    }
    if matches!(method, "eigh" | "eigvalsh") {
        super::expect_argc_range(checker, "linalg", method, args, 1, 2, span);
        expect_array_operand(checker, method, args, 0, "a");
        // UPLO is a string ("L"/"U"); accept a string or None, reject otherwise.
        // A string *literal* is additionally checked to be "L"/"U" (#2144).
        if let Some(a) = args.get(1) {
            let t = checker.infer(&a.value);
            if let zapc_syntax::ast::Expr::Str { value, .. } = &a.value {
                if !matches!(value.as_str(), "L" | "l" | "U" | "u") {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!("linalg.{method}(): UPLO must be \"L\" or \"U\""),
                        expr_span(&a.value),
                    );
                }
            } else if !matches!(t, Ty::Unknown | Ty::Optional(_) | Ty::Str)
                && !is_none_literal(&a.value)
            {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "linalg.{method}() expects a string 'UPLO' (\"L\"/\"U\"), found {}",
                        t.display()
                    ),
                    expr_span(&a.value),
                );
            }
        }
        if method == "eigh" {
            return Some(Ty::Tuple(vec![Ty::Unknown, Ty::Unknown]));
        }
        return Some(Ty::Unknown);
    }
    // det (#2140): a 2-D matrix -> scalar f64; a stack (rank>2) -> an array of
    // determinants (the leading dims).
    if method == "det" {
        super::expect_argc(checker, "linalg", method, args, 1, span);
        expect_array_operand(checker, method, args, 0, "a");
        if let Some(a) = args.first() {
            if let Ty::Array(_, Some(nd)) = checker.infer(&a.value) {
                if nd > 2 {
                    return Some(Ty::Unknown);
                }
            }
        }
        return Some(Ty::Float64);
    }
    // #2150 products / tensor ops. Most return an array (typed `Unknown`); vdot
    // is a scalar. Operands must be arrays (shared #2133 machinery).
    match method {
        "matmul" | "outer" | "cross" | "kron" | "inner" | "vecdot" | "tensordot"
        | "tensorsolve" => {
            super::expect_argc_range(checker, "linalg", method, args, 2, 3, span);
            expect_array_operand(checker, method, args, 0, "a");
            expect_array_operand(checker, method, args, 1, "b");
            // tensordot's optional `axes` and vecdot's/cross's `axis` are ints.
            if matches!(method, "tensordot" | "vecdot" | "cross") {
                if let Some(a) = args.get(2) {
                    let t = checker.infer(&a.value);
                    if !matches!(t, Ty::Unknown | Ty::Bool | Ty::UntypedInt) && !t.is_int() {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!(
                                "linalg.{method}() expects an integer axis/axes, found {}",
                                t.display()
                            ),
                            expr_span(&a.value),
                        );
                    }
                }
            }
            return Some(Ty::Unknown);
        }
        "vdot" => {
            super::expect_argc(checker, "linalg", method, args, 2, span);
            expect_array_operand(checker, method, args, 0, "a");
            expect_array_operand(checker, method, args, 1, "b");
            return Some(Ty::Float64);
        }
        "matrix_transpose" => {
            super::expect_argc(checker, "linalg", method, args, 1, span);
            expect_array_operand(checker, method, args, 0, "x");
            return Some(Ty::Unknown);
        }
        "multi_dot" => {
            super::expect_argc(checker, "linalg", method, args, 1, span);
            // The single argument is a sequence of matrices; inferred loosely.
            checker.infer(&args[0].value);
            return Some(Ty::Unknown);
        }
        "tensorinv" => {
            super::expect_argc_range(checker, "linalg", method, args, 1, 2, span);
            expect_array_operand(checker, method, args, 0, "a");
            if let Some(a) = args.get(1) {
                let t = checker.infer(&a.value);
                if !matches!(t, Ty::Unknown | Ty::Bool | Ty::UntypedInt) && !t.is_int() {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "linalg.tensorinv() expects an integer 'ind', found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            return Some(Ty::Unknown);
        }
        "einsum" => {
            // einsum(subscripts, *operands): a string spec then 1-2 arrays.
            super::expect_argc_range(checker, "linalg", method, args, 2, 3, span);
            if let Some(a) = args.first() {
                let t = checker.infer(&a.value);
                if !matches!(t, Ty::Unknown | Ty::Str) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "linalg.einsum() expects a string subscripts spec, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            expect_array_operand(checker, method, args, 1, "a");
            if args.len() == 3 {
                expect_array_operand(checker, method, args, 2, "b");
            }
            return Some(Ty::Unknown);
        }
        _ => {}
    }
    let (argc, result) = match method {
        "solve" => (2, Ty::Unknown),
        "inv" => (1, Ty::Unknown),
        // `det` is handled above (its result is a scalar for a 2-D matrix, an
        // array for a stack — #2140).
        // `qr` returns (Q, R). (`cholesky` / `svd` are handled above — they take
        // optional kwargs, #2144.)
        "qr" => (1, Ty::Tuple(vec![Ty::Unknown, Ty::Unknown])),
        // Eigensolvers (#928). `eigvals` (general) returns the eigenvalues as a
        // `list[complex]`; `eig` returns (w, v), both `array[complex]`. (`eigh` /
        // `eigvalsh` are handled above — they take an optional UPLO, #2144.)
        "eigvals" => (1, Ty::Unknown),
        "eig" => (1, Ty::Tuple(vec![Ty::Unknown, Ty::Unknown])),
        // `lstsq` / `pinv` are handled above (they take optional kwargs, #2137).
        // `matrix_power(a, p)` — a square matrix raised to an integer power.
        "matrix_power" => (2, Ty::Unknown),
        _ => return None,
    };
    super::expect_argc(checker, "linalg", method, args, argc, span);
    // The matrix operand(s) (#2133). `solve` takes (a, b) — both arrays.
    // (`lstsq`, also (a, b), is handled above with its optional `rcond`.)
    expect_array_operand(checker, method, args, 0, "a");
    if method == "solve" {
        expect_array_operand(checker, method, args, 1, "b");
    }
    // `matrix_power`'s exponent must be a fixed-width integer (#2133): not a
    // float (NumPy raises `TypeError: exponent must be an integer`) and not a
    // `bigint` (no arbitrary-precision path; the i64 domain only).
    if method == "matrix_power" {
        if let Some(a) = args.get(1) {
            let t = checker.infer(&a.value);
            let ok = matches!(t, Ty::Unknown | Ty::Bool | Ty::UntypedInt) || t.is_int();
            if !ok || matches!(t, Ty::Bigint) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "linalg.matrix_power() expects an integer exponent, found {}",
                        t.display()
                    ),
                    expr_span(&a.value),
                );
            }
        }
    }
    Some(result)
}

/// Whether an expression is the literal `None` (so `norm(a, None)` is accepted
/// as "use the default ord", #2133).
fn is_none_literal(e: &zapc_syntax::ast::Expr) -> bool {
    matches!(e, zapc_syntax::ast::Expr::None(_))
}
