//! `linalg` module — lowering facet (#926 D-0183, #927 D-0184, #928 D-0185).
//!
//! Emits the LAPACK-backed `zap_linalg_*` runtime calls (implemented in
//! `zaprt.c`): solve / inv / det (#926), the decompositions cholesky / qr / svd
//! (#927), and the eigensolvers / least squares / norm / pinv / matrix_power
//! (#928). Each can raise a catchable `ValueError` (bad shape / singular /
//! non-convergent / no provider), so all route through `throwing_call`. Array
//! results are typed `Ty::Array` (f64) — like matmul — so indexing/`len` route to
//! the array ops, not the generic-pointer/string paths; `eigvals` returns an
//! `array[complex]` and the multi-output ops (eig/qr/svd/eigh/lstsq) assemble a
//! tuple.
//! Sema has type-checked these calls.

use zapc_syntax::ast;

use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "linalg",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        "solve" => {
            if args.len() != 2 {
                return Err(err("linalg.solve expects (a, b)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (b, bt) = lowerer.expr(&args[1].value)?;
            reject_complex(method, &bt)?;
            // Result has b's rank (x matches b: a vector for 1-D b, a matrix for
            // 2-D b), always f64. Require a statically-ranked array, as matmul does.
            let b_nd = match bt {
                Ty::Array(_, nd) => nd,
                _ => return Err(err("linalg.solve: b must be a 1-D or 2-D array")),
            };
            let a_nd = match at {
                Ty::Array(_, nd) => nd,
                _ => return Err(err("linalg.solve: a must be a 2-D array or a stack")),
            };
            // Stacked solve (#2358): a (…,M,M) and/or b with rank > 2 broadcast
            // their leading dims. b is a stack of vectors iff b.ndim == a.ndim-1
            // (result …,M), else a stack of RHS matrices (result …,M,K); the
            // runtime raises on a lone 1-D b against a stack (NumPy 2.0 rule).
            if a_nd > 2 || b_nd > 2 {
                let out_nd = if b_nd + 1 == a_nd {
                    a_nd - 1
                } else if b_nd >= 2 {
                    a_nd.max(b_nd)
                } else {
                    return Err(err(
                        "linalg.solve: a 1-D b cannot be broadcast against a stack of \
                         matrices (give b as a stack of vectors, b.ndim == a.ndim - 1, \
                         or a stack of RHS matrices)",
                    ));
                };
                let out = Ty::Array(Dtype::F64, out_nd);
                let d = lowerer.new_value(out);
                lowerer.throwing_call(Some(d), "zap_linalg_solve_batched", vec![a, b]);
                return Ok(Some((d, out)));
            }
            let out = Ty::Array(Dtype::F64, b_nd);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_solve", vec![a, b]);
            Ok(Some((d, out)))
        }
        "inv" => {
            if args.len() != 1 {
                return Err(err("linalg.inv expects (a)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            // Batched (#2140): a stack (rank>2) inverts each matrix, same shape.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let out = Ty::Array(Dtype::F64, nd);
                    let d = lowerer.new_value(out);
                    lowerer.throwing_call(Some(d), "zap_linalg_inv_batched", vec![a]);
                    return Ok(Some((d, out)));
                }
            }
            let out = Ty::Array(Dtype::F64, 2);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_inv", vec![a]);
            Ok(Some((d, out)))
        }
        "det" => {
            if args.len() != 1 {
                return Err(err("linalg.det expects (a)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            // Batched (#2140): det of a stack (rank>2) -> an array of
            // determinants shaped like the leading dims.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let out = Ty::Array(Dtype::F64, nd - 2);
                    let d = lowerer.new_value(out);
                    lowerer.throwing_call(Some(d), "zap_linalg_det_batched", vec![a]);
                    return Ok(Some((d, out)));
                }
            }
            let d = lowerer.new_value(Ty::F64);
            lowerer.throwing_call(Some(d), "zap_linalg_det", vec![a]);
            Ok(Some((d, Ty::F64)))
        }
        "cholesky" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("linalg.cholesky expects (a[, upper])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            // upper (#2144): default lower L; True -> upper U = Lᵀ.
            let upper = match args.get(1) {
                Some(x) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    lowerer.coerce(v, vt, Ty::I64)
                }
                None => lowerer.iconst(Ty::I64, 0),
            };
            // Stacked (#2358): a (…,M,M) stack -> one factor per matrix, same shape.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let out = Ty::Array(Dtype::F64, nd);
                    let d = lowerer.new_value(out);
                    lowerer.throwing_call(Some(d), "zap_linalg_cholesky_batched", vec![a, upper]);
                    return Ok(Some((d, out)));
                }
            }
            let out = Ty::Array(Dtype::F64, 2);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_cholesky", vec![a, upper]);
            Ok(Some((d, out)))
        }
        // qr / svd return a tuple of arrays — one runtime call per output, then
        // assemble the tuple (the where()/nonzero pattern). f64 throughout.
        "qr" => {
            if args.len() != 1 {
                return Err(err("linalg.qr expects (a)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            // Stacked (#2358): Q is (…,M,K), R is (…,K,N), K=min(M,N) — both keep
            // the input rank.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let elems = vec![Ty::Array(Dtype::F64, nd), Ty::Array(Dtype::F64, nd)];
                    let fns = ["zap_linalg_qr_q_batched", "zap_linalg_qr_r_batched"];
                    return Ok(Some(tuple_of_outputs(lowerer, &[a], &elems, &fns)));
                }
            }
            let elems = vec![Ty::Array(Dtype::F64, 2), Ty::Array(Dtype::F64, 2)];
            let fns = ["zap_linalg_qr_q", "zap_linalg_qr_r"];
            Ok(Some(tuple_of_outputs(lowerer, &[a], &elems, &fns)))
        }
        "svd" => {
            if args.is_empty() || args.len() > 4 {
                return Err(err(
                    "linalg.svd expects (a[, full_matrices, compute_uv, hermitian])",
                ));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            // `compute_uv` (output arity) and `hermitian` are validated/rejected
            // in sema (#2144, decisions/stdlib/2144-linalg-decomp-options.md:
            // values-only -> linalg.svdvals, symmetric -> linalg.eigh). Here svd
            // always returns the (U, S, Vt) tuple; `full_matrices` (NumPy default
            // True) is a runtime flag — only the U/Vt dims differ, rank 2 either
            // way. `args[1]` is full_matrices after the seam reorder.
            let full = match args.get(1) {
                Some(x) if !matches!(x.value, ast::Expr::None(_)) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    lowerer.coerce(v, vt, Ty::I64)
                }
                _ => lowerer.iconst(Ty::I64, 1),
            };
            // Stacked (#2358): U/Vt keep the input rank, S drops the last axis.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let elems = vec![
                        Ty::Array(Dtype::F64, nd),     // U  (…,M,{M|K})
                        Ty::Array(Dtype::F64, nd - 1), // S  (…,K)
                        Ty::Array(Dtype::F64, nd),     // Vt (…,{N|K},N)
                    ];
                    let fns = [
                        "zap_linalg_svd_u_batched",
                        "zap_linalg_svd_s_batched",
                        "zap_linalg_svd_vt_batched",
                    ];
                    return Ok(Some(tuple_of_outputs(lowerer, &[a, full], &elems, &fns)));
                }
            }
            let elems = vec![
                Ty::Array(Dtype::F64, 2), // U
                Ty::Array(Dtype::F64, 1), // S
                Ty::Array(Dtype::F64, 2), // Vt
            ];
            let fns = ["zap_linalg_svd_u", "zap_linalg_svd_s", "zap_linalg_svd_vt"];
            Ok(Some(tuple_of_outputs(lowerer, &[a, full], &elems, &fns)))
        }
        // eigvals (#928, migrated #928-eig): general matrix -> eigenvalues as a
        // 1-D `array[complex]` (the complex array dtype, #938).
        "eigvals" => {
            if args.len() != 1 {
                return Err(err("linalg.eigvals expects (a)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            // Stacked (#2358): a (…,M,M) stack -> (…,M) complex eigenvalues.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let out = Ty::Array(Dtype::Complex, nd - 1);
                    let d = lowerer.new_value(out);
                    lowerer.throwing_call(Some(d), "zap_linalg_eigvals_batched", vec![a]);
                    return Ok(Some((d, out)));
                }
            }
            let out = Ty::Array(Dtype::Complex, 1);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_eigvals", vec![a]);
            Ok(Some((d, out)))
        }
        // eig (#928-eig): general matrix -> (w, v), the eigenvalues (1-D) and the
        // complex eigenvector matrix (2-D, columns = eigenvectors), both complex.
        "eig" => {
            if args.len() != 1 {
                return Err(err("linalg.eig expects (a)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            // Stacked (#2358): w is (…,M), v is (…,M,M), both complex.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let elems = vec![
                        Ty::Array(Dtype::Complex, nd - 1),
                        Ty::Array(Dtype::Complex, nd),
                    ];
                    let fns = ["zap_linalg_eig_w_batched", "zap_linalg_eig_v_batched"];
                    return Ok(Some(tuple_of_outputs(lowerer, &[a], &elems, &fns)));
                }
            }
            let elems = vec![Ty::Array(Dtype::Complex, 1), Ty::Array(Dtype::Complex, 2)];
            let fns = ["zap_linalg_eig_w", "zap_linalg_eig_v"];
            Ok(Some(tuple_of_outputs(lowerer, &[a], &elems, &fns)))
        }
        // eigh (#928): symmetric matrix -> (w ascending real, v real eigenvectors).
        "eigh" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("linalg.eigh expects (a[, UPLO])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let uplo = uplo_str(lowerer, args.get(1))?; // #2144
                                                        // Stacked (#2358): w is (…,M) ascending, v is (…,M,M), both real.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let elems = vec![Ty::Array(Dtype::F64, nd - 1), Ty::Array(Dtype::F64, nd)];
                    let fns = ["zap_linalg_eigh_w_batched", "zap_linalg_eigh_v_batched"];
                    return Ok(Some(tuple_of_outputs(lowerer, &[a, uplo], &elems, &fns)));
                }
            }
            let elems = vec![Ty::Array(Dtype::F64, 1), Ty::Array(Dtype::F64, 2)];
            let fns = ["zap_linalg_eigh_w", "zap_linalg_eigh_v"];
            Ok(Some(tuple_of_outputs(lowerer, &[a, uplo], &elems, &fns)))
        }
        "eigvalsh" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("linalg.eigvalsh expects (a[, UPLO])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let uplo = uplo_str(lowerer, args.get(1))?; // #2144
                                                        // Stacked (#2358): a (…,M,M) stack -> (…,M) ascending real eigenvalues.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let out = Ty::Array(Dtype::F64, nd - 1);
                    let d = lowerer.new_value(out);
                    lowerer.throwing_call(Some(d), "zap_linalg_eigh_w_batched", vec![a, uplo]);
                    return Ok(Some((d, out)));
                }
            }
            let out = Ty::Array(Dtype::F64, 1);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_eigh_w", vec![a, uplo]);
            Ok(Some((d, out)))
        }
        // lstsq (#928): (a, b) -> (solution, residuals, rank, singular_values) —
        // a mixed tuple (rank is an int, the rest arrays), each its own hand-off.
        "lstsq" => {
            if args.len() < 2 || args.len() > 3 {
                return Err(err("linalg.lstsq expects (a, b[, rcond])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (b, bt) = lowerer.expr(&args[1].value)?;
            reject_complex(method, &bt)?;
            // lstsq is NOT stacked (#2358, decisions/stdlib/2358-linalg-stacked-rest.md):
            // NumPy's lstsq requires a 2-D `a`, and its `rank`/`residuals` outputs
            // vary per matrix (so they cannot form a rectangular stack). Reject a
            // rank > 2 operand with a clear message rather than mis-looping it.
            if matches!(at, Ty::Array(_, nd) if nd > 2) || matches!(bt, Ty::Array(_, nd) if nd > 2)
            {
                return Err(err(
                    "linalg.lstsq: stacked (N-D) least squares is not supported — NumPy's \
                     lstsq takes a 2-D matrix only (its rank/residuals are per-matrix and \
                     cannot be stacked); solve a single 2-D system, or use a batched solve",
                ));
            }
            // rcond (#2137): omitted / None uses NumPy 2.0's default rank cutoff
            // (eps * max(M, N) * σ_max); a given value (including a negative one
            // for LAPACK's legacy machine-eps) is passed through to dgelsd. The
            // "default" signal is a separate `has_rcond` flag.
            let (rcond, has_rcond) = match args.get(2) {
                Some(x) if !matches!(x.value, ast::Expr::None(_)) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    (lowerer.coerce(v, vt, Ty::F64), 1i64)
                }
                _ => (lowerer.fconst(Ty::F64, 0.0), 0i64),
            };
            let has = lowerer.iconst(Ty::I64, has_rcond);
            let x_nd = match bt {
                Ty::Array(_, nd) => nd,
                _ => return Err(err("linalg.lstsq: b must be a 1-D or 2-D array")),
            };
            let elems = vec![
                Ty::Array(Dtype::F64, x_nd), // solution (b's rank)
                Ty::Array(Dtype::F64, 1),    // residuals (1-D, possibly empty)
                Ty::I64,                     // effective rank
                Ty::Array(Dtype::F64, 1),    // singular values
            ];
            let fns = [
                "zap_linalg_lstsq_x",
                "zap_linalg_lstsq_resid",
                "zap_linalg_lstsq_rank",
                "zap_linalg_lstsq_s",
            ];
            Ok(Some(tuple_of_outputs(
                lowerer,
                &[a, b, rcond, has],
                &elems,
                &fns,
            )))
        }
        // norm (#928): scalar f64. `ord` is optional; when omitted it lowers to a
        // NaN sentinel the runtime reads as "default" (2-norm / Frobenius).
        // norm(x, ord=None, axis=None, keepdims=False) (#2133/#2136/#2146):
        // numeric or string ("fro"/"nuc") ord; an int/tuple `axis` makes the
        // result an array; `keepdims` is literal (it changes the rank).
        "norm" => {
            if args.is_empty() || args.len() > 4 {
                return Err(err("linalg.norm expects (x[, ord, axis, keepdims])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let ndim = norm_input_rank(&at)?;
            let r = lower_norm_family(
                lowerer,
                a,
                ndim,
                args.get(1),
                args.get(2),
                args.get(3),
                f64::NAN, // default ord: the "no ord" sentinel (has_ord=0)
                false,
            )?;
            Ok(Some(r))
        }
        // vector_norm(x, axis=None, keepdims=False, ord=2): a flattened vector
        // norm (default ord 2) when no axis, else per-slice (#2146).
        "vector_norm" => {
            if args.is_empty() || args.len() > 4 {
                return Err(err("linalg.vector_norm expects (x[, axis, keepdims, ord])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let ndim = norm_input_rank(&at)?;
            let r = lower_norm_family(
                lowerer,
                a,
                ndim,
                args.get(3), // ord
                args.get(1), // axis
                args.get(2), // keepdims
                2.0,         // default ord = 2
                true,        // flatten the whole array when no axis
            )?;
            Ok(Some(r))
        }
        // matrix_norm(x, ord="fro", keepdims=False): a 2-D matrix norm (#2146).
        "matrix_norm" => {
            if args.is_empty() || args.len() > 3 {
                return Err(err("linalg.matrix_norm expects (x[, ord, keepdims])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let ndim = norm_input_rank(&at)?;
            // matrix_norm reduces the last two axes; a plain 2-D input with
            // keepdims=False is the scalar matrix norm. Default ord "fro" is
            // passed as the string so the runtime takes the Frobenius path.
            let keepdims = parse_keepdims(args.get(2))?;
            let (ord, has_ord, ord_str) = resolve_ord(lowerer, args.get(1), f64::NAN)?;
            let has = lowerer.iconst(Ty::I64, has_ord);
            if !keepdims {
                let d = lowerer.new_value(Ty::F64);
                lowerer.throwing_call(Some(d), "zap_linalg_norm", vec![a, ord, has, ord_str]);
                return Ok(Some((d, Ty::F64)));
            }
            // keepdims on a 2-D -> (1,1) via the pair-axis reduction.
            let a0 = lowerer.iconst(Ty::I64, ndim - 2);
            let a1 = lowerer.iconst(Ty::I64, ndim - 1);
            let na = lowerer.iconst(Ty::I64, 2);
            let kd = lowerer.iconst(Ty::I64, 1);
            let out = Ty::Array(Dtype::F64, ndim as u8);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(
                Some(d),
                "zap_linalg_norm_axis",
                vec![a, ord, has, a0, a1, na, kd],
            );
            Ok(Some((d, out)))
        }
        "pinv" => {
            if args.is_empty() || args.len() > 4 {
                return Err(err("linalg.pinv expects (a[, rcond, rtol, hermitian])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            // rcond (#2137, NumPy default 1e-15); rtol (the Array-API name:
            // when given it overrides rcond); hermitian (symmetric fast path via
            // the eigendecomposition). rtol's "given" signal is a `has_rtol`
            // flag so None falls back to rcond.
            let rcond = match args.get(1) {
                Some(x) if !matches!(x.value, ast::Expr::None(_)) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    lowerer.coerce(v, vt, Ty::F64)
                }
                _ => lowerer.fconst(Ty::F64, 1e-15),
            };
            let (rtol, has_rtol) = match args.get(2) {
                Some(x) if !matches!(x.value, ast::Expr::None(_)) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    (lowerer.coerce(v, vt, Ty::F64), 1i64)
                }
                _ => (lowerer.fconst(Ty::F64, 0.0), 0i64),
            };
            let hermitian = match args.get(3) {
                Some(x) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    lowerer.coerce(v, vt, Ty::I64)
                }
                None => lowerer.iconst(Ty::I64, 0),
            };
            let has = lowerer.iconst(Ty::I64, has_rtol);
            // Stacked (#2358): a (…,M,N) stack -> (…,N,M) pseudo-inverses.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let out = Ty::Array(Dtype::F64, nd);
                    let d = lowerer.new_value(out);
                    lowerer.throwing_call(
                        Some(d),
                        "zap_linalg_pinv_batched",
                        vec![a, rcond, rtol, has, hermitian],
                    );
                    return Ok(Some((d, out)));
                }
            }
            let out = Ty::Array(Dtype::F64, 2);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(
                Some(d),
                "zap_linalg_pinv",
                vec![a, rcond, rtol, has, hermitian],
            );
            Ok(Some((d, out)))
        }
        // matrix_power (#928): a**p for an integer p (binary exponentiation over
        // matmul; p<0 inverts). f64 result this slice.
        "matrix_power" => {
            if args.len() != 2 {
                return Err(err("linalg.matrix_power expects (a, p)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (p, pt) = lowerer.expr(&args[1].value)?;
            let p = lowerer.coerce(p, pt, Ty::I64);
            // Dtype policy (#2142, decisions/stdlib/2142-linalg-dtype.md): an
            // integer base keeps its exact integer dtype — matrix_power of an
            // integer matrix is computed with exact integer matmul (NumPy returns
            // an integer array for p >= 0), so `matrix_power(array[i64](...), 34)`
            // no longer loses precision to an f64 intermediate. A negative power
            // of an integer matrix raises LinAlgError at runtime (not an integer).
            // A float base computes in f64 (f32 widens to f64 — a recorded
            // decision). The result dtype is threaded to the runtime.
            let base_dtype = match at {
                Ty::Array(d, _) => d,
                _ => Dtype::F64,
            };
            let out_dtype = if base_dtype.is_float() || matches!(base_dtype, Dtype::Complex) {
                Dtype::F64
            } else {
                base_dtype
            };
            // Stacked (#2358): a (…,M,M) stack -> same-shape powers (per matrix),
            // preserving the base dtype policy above.
            if let Ty::Array(_, nd) = at {
                if nd > 2 {
                    let out = Ty::Array(out_dtype, nd);
                    let code = lowerer.iconst(Ty::I64, out_dtype.code());
                    let d = lowerer.new_value(out);
                    lowerer.throwing_call(
                        Some(d),
                        "zap_linalg_matrix_power_batched",
                        vec![a, p, code],
                    );
                    return Ok(Some((d, out)));
                }
            }
            let out = Ty::Array(out_dtype, 2);
            let code = lowerer.iconst(Ty::I64, out_dtype.code());
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_matrix_power", vec![a, p, code]);
            Ok(Some((d, out)))
        }
        // #2148: slogdet -> (sign, logabsdet); svdvals; matrix_rank; cond;
        // trace (dtype-aware scalar); diagonal (dtype-preserving 1-D array).
        "slogdet" => {
            if args.len() != 1 {
                return Err(err("linalg.slogdet expects (a)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let elems = vec![Ty::F64, Ty::F64];
            let fns = ["zap_linalg_slogdet_sign", "zap_linalg_slogdet_logabs"];
            Ok(Some(tuple_of_outputs(lowerer, &[a], &elems, &fns)))
        }
        "svdvals" => {
            if args.len() != 1 {
                return Err(err("linalg.svdvals expects (x)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let out = Ty::Array(Dtype::F64, 1);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_svdvals", vec![a]);
            Ok(Some((d, out)))
        }
        "matrix_rank" => {
            if args.is_empty() || args.len() > 4 {
                return Err(err(
                    "linalg.matrix_rank expects (A[, tol, hermitian, rtol])",
                ));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (tol, has_tol) = optional_f64(lowerer, args.get(1))?;
            let hermitian = match args.get(2) {
                Some(x) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    lowerer.coerce(v, vt, Ty::I64)
                }
                None => lowerer.iconst(Ty::I64, 0),
            };
            let (rtol, has_rtol) = optional_f64(lowerer, args.get(3))?;
            let ht = lowerer.iconst(Ty::I64, has_tol);
            let hr = lowerer.iconst(Ty::I64, has_rtol);
            let d = lowerer.new_value(Ty::I64);
            lowerer.throwing_call(
                Some(d),
                "zap_linalg_matrix_rank",
                vec![a, tol, ht, rtol, hr, hermitian],
            );
            Ok(Some((d, Ty::I64)))
        }
        "cond" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("linalg.cond expects (x[, p])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (p, has_p) = optional_f64(lowerer, args.get(1))?;
            let hp = lowerer.iconst(Ty::I64, has_p);
            let d = lowerer.new_value(Ty::F64);
            lowerer.throwing_call(Some(d), "zap_linalg_cond", vec![a, p, hp]);
            Ok(Some((d, Ty::F64)))
        }
        "trace" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("linalg.trace expects (x[, offset])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let offset = match args.get(1) {
                Some(x) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    lowerer.coerce(v, vt, Ty::I64)
                }
                None => lowerer.iconst(Ty::I64, 0),
            };
            // Dtype-aware (#2142): integer matrix -> exact i64 sum; float -> f64.
            let is_int = match &at {
                Ty::Array(d, _) => !d.is_float() && !matches!(d, Dtype::Complex),
                _ => false,
            };
            if is_int {
                let d = lowerer.new_value(Ty::I64);
                lowerer.throwing_call(Some(d), "zap_linalg_trace_i", vec![a, offset]);
                Ok(Some((d, Ty::I64)))
            } else {
                let d = lowerer.new_value(Ty::F64);
                lowerer.throwing_call(Some(d), "zap_linalg_trace_f", vec![a, offset]);
                Ok(Some((d, Ty::F64)))
            }
        }
        "diagonal" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("linalg.diagonal expects (x[, offset])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let offset = match args.get(1) {
                Some(x) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    lowerer.coerce(v, vt, Ty::I64)
                }
                None => lowerer.iconst(Ty::I64, 0),
            };
            // diagonal preserves the input dtype (it selects elements, #2148).
            let out_dtype = match &at {
                Ty::Array(d, _) => *d,
                _ => Dtype::F64,
            };
            let out = Ty::Array(out_dtype, 1);
            let code = lowerer.iconst(Ty::I64, out_dtype.code());
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_diagonal", vec![a, offset, code]);
            Ok(Some((d, out)))
        }
        // #2150 products / tensor ops.
        "matmul" => {
            if args.len() != 2 {
                return Err(err("linalg.matmul expects (x1, x2)"));
            }
            let span = args[0].span;
            let r =
                lower_matmul_exprs(lowerer, args[0].value.clone(), args[1].value.clone(), span)?;
            Ok(Some(r))
        }
        "multi_dot" => {
            if args.len() != 1 {
                return Err(err("linalg.multi_dot expects a list of matrices"));
            }
            let elems = match &args[0].value {
                ast::Expr::List(xs, _) if xs.len() >= 2 => xs.clone(),
                _ => {
                    return Err(err(
                        "linalg.multi_dot expects a list literal of at least two matrices",
                    ))
                }
            };
            let span = args[0].span;
            let mut acc = elems[0].clone();
            for e in &elems[1..] {
                // Fold left: (((A @ B) @ C) ...). Re-synthesize each step as an
                // expression so the result carries a type for the next matmul.
                let next = ast::Expr::Binary {
                    op: ast::BinOp::MatMul,
                    lhs: Box::new(acc),
                    rhs: Box::new(e.clone()),
                    span,
                };
                acc = next;
            }
            let r = lowerer.expr(&acc)?;
            Ok(Some(r))
        }
        "tensordot" => {
            if args.len() < 2 || args.len() > 3 {
                return Err(err("linalg.tensordot expects (a, b[, axes])"));
            }
            // axes default 2; axes==1 -> matmul/dot; axes==2 -> full contraction
            // (flattened dot). Other axes values are not yet supported (recorded).
            let axes = match args.get(2) {
                None => 2,
                Some(x) => crate::lower::const_int_value(&x.value).ok_or_else(|| {
                    err("linalg.tensordot: axes must be an integer literal (1 or 2)")
                })?,
            };
            let span = args[0].span;
            match axes {
                1 => {
                    let r = lower_matmul_exprs(
                        lowerer,
                        args[0].value.clone(),
                        args[1].value.clone(),
                        span,
                    )?;
                    Ok(Some(r))
                }
                2 => {
                    let (a, at) = lowerer.expr(&args[0].value)?;
                    reject_complex(method, &at)?;
                    let (b, bt) = lowerer.expr(&args[1].value)?;
                    reject_complex(method, &bt)?;
                    let d = lowerer.new_value(Ty::F64);
                    lowerer.throwing_call(Some(d), "zap_linalg_vdot", vec![a, b]);
                    Ok(Some((d, Ty::F64)))
                }
                _ => Err(err(
                    "linalg.tensordot: only axes=1 or axes=2 are supported (see \
                     decisions/stdlib/2150-linalg-products.md)",
                )),
            }
        }
        "outer" => {
            if args.len() != 2 {
                return Err(err("linalg.outer expects (a, b)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (b, bt) = lowerer.expr(&args[1].value)?;
            reject_complex(method, &bt)?;
            let out = Ty::Array(Dtype::F64, 2);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_outer", vec![a, b]);
            Ok(Some((d, out)))
        }
        "cross" => {
            if args.len() < 2 || args.len() > 3 {
                return Err(err("linalg.cross expects (x1, x2[, axis])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (b, bt) = lowerer.expr(&args[1].value)?;
            reject_complex(method, &bt)?;
            let out = Ty::Array(Dtype::F64, 1);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_cross", vec![a, b]);
            Ok(Some((d, out)))
        }
        "kron" => {
            if args.len() != 2 {
                return Err(err("linalg.kron expects (a, b)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (b, bt) = lowerer.expr(&args[1].value)?;
            reject_complex(method, &bt)?;
            // Result rank follows the operand rank (both 1-D -> 1-D, both 2-D -> 2-D).
            let nd = match at {
                Ty::Array(_, nd) => nd,
                _ => 2,
            };
            let out = Ty::Array(Dtype::F64, nd);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_kron", vec![a, b]);
            Ok(Some((d, out)))
        }
        "matrix_transpose" => {
            if args.len() != 1 {
                return Err(err("linalg.matrix_transpose expects (x)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let out_dtype = match at {
                Ty::Array(d, _) => d,
                _ => Dtype::F64,
            };
            let out = Ty::Array(out_dtype, 2);
            let code = lowerer.iconst(Ty::I64, out_dtype.code());
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_matrix_transpose", vec![a, code]);
            Ok(Some((d, out)))
        }
        "vdot" => {
            if args.len() != 2 {
                return Err(err("linalg.vdot expects (a, b)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (b, bt) = lowerer.expr(&args[1].value)?;
            reject_complex(method, &bt)?;
            let d = lowerer.new_value(Ty::F64);
            lowerer.throwing_call(Some(d), "zap_linalg_vdot", vec![a, b]);
            Ok(Some((d, Ty::F64)))
        }
        "inner" | "vecdot" => {
            if args.len() < 2 || args.len() > 3 {
                return Err(err("linalg.inner/vecdot expects (a, b[, axis])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (b, bt) = lowerer.expr(&args[1].value)?;
            reject_complex(method, &bt)?;
            let nd = match at {
                Ty::Array(_, nd) => nd,
                _ => 1,
            };
            if nd == 1 {
                // 1-D: both reduce to a scalar dot.
                let d = lowerer.new_value(Ty::F64);
                lowerer.throwing_call(Some(d), "zap_linalg_vdot", vec![a, b]);
                Ok(Some((d, Ty::F64)))
            } else {
                // inner -> (ma, mb) matrix; vecdot -> (m,) row-wise.
                let (sym, out) = if method == "inner" {
                    ("zap_linalg_inner", Ty::Array(Dtype::F64, 2))
                } else {
                    ("zap_linalg_vecdot", Ty::Array(Dtype::F64, 1))
                };
                let d = lowerer.new_value(out);
                lowerer.throwing_call(Some(d), sym, vec![a, b]);
                Ok(Some((d, out)))
            }
        }
        "tensorinv" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("linalg.tensorinv expects (a[, ind])"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let ind = match args.get(1) {
                None => lowerer.iconst(Ty::I64, 2),
                Some(x) => {
                    let (v, vt) = lowerer.expr(&x.value)?;
                    lowerer.coerce(v, vt, Ty::I64)
                }
            };
            let nd = match at {
                Ty::Array(_, nd) => nd,
                _ => 2,
            };
            let out = Ty::Array(Dtype::F64, nd);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_tensorinv", vec![a, ind]);
            Ok(Some((d, out)))
        }
        "tensorsolve" => {
            if args.len() != 2 {
                return Err(err("linalg.tensorsolve expects (a, b)"));
            }
            let (a, at) = lowerer.expr(&args[0].value)?;
            reject_complex(method, &at)?;
            let (b, bt) = lowerer.expr(&args[1].value)?;
            reject_complex(method, &bt)?;
            let a_nd = match at {
                Ty::Array(_, nd) => nd as i64,
                _ => 2,
            };
            let b_nd = match bt {
                Ty::Array(_, nd) => nd as i64,
                _ => 1,
            };
            let xrank = (a_nd - b_nd).max(1) as u8;
            let out = Ty::Array(Dtype::F64, xrank);
            let d = lowerer.new_value(out);
            lowerer.throwing_call(Some(d), "zap_linalg_tensorsolve", vec![a, b]);
            Ok(Some((d, out)))
        }
        "einsum" => {
            if args.len() < 2 || args.len() > 3 {
                return Err(err("linalg.einsum expects (subscripts, a[, b])"));
            }
            let spec = match &args[0].value {
                ast::Expr::Str { value, .. } => value.clone(),
                _ => {
                    return Err(err(
                        "linalg.einsum: the subscripts spec must be a string literal",
                    ))
                }
            };
            let out_rank = einsum_out_rank(&spec);
            let (spec_v, _) = lowerer.expr(&args[0].value)?;
            let (a, at) = lowerer.expr(&args[1].value)?;
            reject_complex(method, &at)?;
            let nops = (args.len() - 1) as i64;
            let b_v = if nops == 2 {
                let (bv, bt) = lowerer.expr(&args[2].value)?;
                reject_complex(method, &bt)?;
                bv
            } else {
                let d = lowerer.new_value(Ty::Ptr);
                lowerer.emit(Inst::NullConst { dest: d });
                d
            };
            let nops_v = lowerer.iconst(Ty::I64, nops);
            if out_rank == 0 {
                let d = lowerer.new_value(Ty::F64);
                lowerer.throwing_call(
                    Some(d),
                    "zap_linalg_einsum_scalar",
                    vec![spec_v, a, b_v, nops_v],
                );
                Ok(Some((d, Ty::F64)))
            } else {
                let out = Ty::Array(Dtype::F64, out_rank as u8);
                let d = lowerer.new_value(out);
                lowerer.throwing_call(Some(d), "zap_linalg_einsum", vec![spec_v, a, b_v, nops_v]);
                Ok(Some((d, out)))
            }
        }
        _ => Ok(None),
    }
}

/// Reject a complex array operand (#2134). linalg's LAPACK kernels read real
/// (f64) lanes via `mm_load_f`, which has no complex case and falls through to
/// the `int64` default — a complex input would be read as the raw bits of its
/// f64 lanes and return garbage (about `4.6e18`). As in the #1719 `@`/`dot`
/// guard, reject it at lowering with a clean compile-time error, not a
/// corrupting run; the real complex kernels (LAPACK `z*` routines) are deferred
/// to the complex-array epic #938, which removes this guard.
/// Lower an optional numeric scalar argument that may be absent or `None`: it
/// coerces a supplied value to f64 and returns `(value, 1)`; an absent / `None`
/// argument returns `(0.0, 0)` so the runtime uses its default (`rcond`/`rtol`/
/// `tol`/`p`). The `has_*` int is iconst'd by the caller.
fn optional_f64(lowerer: &mut FnLower, arg: Option<&ast::Arg>) -> Result<(Value, i64), LowerError> {
    match arg {
        Some(x) if !matches!(x.value, ast::Expr::None(_)) => {
            let (v, vt) = lowerer.expr(&x.value)?;
            Ok((lowerer.coerce(v, vt, Ty::F64), 1))
        }
        _ => Ok((lowerer.fconst(Ty::F64, 0.0), 0)),
    }
}

/// Lower a `UPLO=` argument to the string the runtime reads (#2144): the given
/// string value, or the default `"L"` (lower) when absent / `None`. The runtime
/// wrapper reads the first byte ('U'/'u' -> upper), so this works whether UPLO
/// is a positional literal or a materialized keyword value (sema already checked
/// it is a string).
fn uplo_str(lowerer: &mut FnLower, arg: Option<&ast::Arg>) -> Result<Value, LowerError> {
    match arg {
        Some(x) if !matches!(x.value, ast::Expr::None(_)) => Ok(lowerer.expr(&x.value)?.0),
        _ => {
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::StrConst {
                dest: d,
                bytes: b"L".to_vec(),
            });
            Ok(d)
        }
    }
}

/// Resolve a `norm`/`vector_norm`/`matrix_norm` `ord` argument into
/// `(ord_f64, has_ord, ord_str_ptr)` for the runtime (#2146): a numeric ord ->
/// `(value, 1, null)`; a string literal `"fro"`/`"nuc"` -> `(0, 0, <string>)`;
/// absent / `None` -> `(default_f64, 0, null)`. The string literal survives the
/// seam keyword-materialization path (pure literals are kept in place).
fn resolve_ord(
    lowerer: &mut FnLower,
    arg: Option<&ast::Arg>,
    default_f64: f64,
) -> Result<(Value, i64, Value), LowerError> {
    let null_str = {
        let d = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::NullConst { dest: d });
        d
    };
    match arg {
        None => Ok((lowerer.fconst(Ty::F64, default_f64), 0, null_str)),
        Some(x) => match &x.value {
            ast::Expr::None(_) => Ok((lowerer.fconst(Ty::F64, default_f64), 0, null_str)),
            ast::Expr::Str { .. } => {
                let (s, _) = lowerer.expr(&x.value)?;
                Ok((lowerer.fconst(Ty::F64, 0.0), 0, s))
            }
            _ => {
                let (v, vt) = lowerer.expr(&x.value)?;
                Ok((lowerer.coerce(v, vt, Ty::F64), 1, null_str))
            }
        },
    }
}

/// Parse a literal `axis=` argument into `(axis0, axis1, naxis)` (#2146): an
/// integer literal -> a single axis; a 2-tuple of integer literals -> a pair;
/// absent / `None` -> `naxis = 0` (no axis). A non-literal axis is rejected (the
/// result rank must be known at compile time).
fn parse_axis(arg: Option<&ast::Arg>) -> Result<(i64, i64, i64), LowerError> {
    match arg {
        None => Ok((0, 0, 0)),
        Some(x) => match &x.value {
            ast::Expr::None(_) => Ok((0, 0, 0)),
            ast::Expr::Tuple(elems, _) if elems.len() == 2 => {
                let a0 = crate::lower::const_int_value(&elems[0]);
                let a1 = crate::lower::const_int_value(&elems[1]);
                match (a0, a1) {
                    (Some(a0), Some(a1)) => Ok((a0, a1, 2)),
                    _ => Err(err("linalg.norm: axis tuple must be integer literals")),
                }
            }
            other => match crate::lower::const_int_value(other) {
                Some(v) => Ok((v, 0, 1)),
                None => Err(err(
                    "linalg.norm: axis must be an integer or 2-tuple literal",
                )),
            },
        },
    }
}

/// Parse a literal `keepdims=` bool (#2146); non-literal is rejected (it changes
/// the result rank). Absent / `None` -> false.
fn parse_keepdims(arg: Option<&ast::Arg>) -> Result<bool, LowerError> {
    match arg {
        None => Ok(false),
        Some(x) => match &x.value {
            ast::Expr::Bool(b, _) => Ok(*b),
            ast::Expr::None(_) => Ok(false),
            _ => Err(err("linalg.norm: keepdims must be a literal True or False")),
        },
    }
}

/// Shared lowering for `norm` / `vector_norm` / `matrix_norm` (#2146). `ndim` is
/// the input rank; `default_ord` is the ord used when omitted; `flatten_scalar`
/// (vector_norm) sends the no-axis case to the flattened vector norm rather than
/// the rank-aware scalar norm.
#[allow(clippy::too_many_arguments)]
fn lower_norm_family(
    lowerer: &mut FnLower,
    a: Value,
    ndim: i64,
    ord_arg: Option<&ast::Arg>,
    axis_arg: Option<&ast::Arg>,
    keepdims_arg: Option<&ast::Arg>,
    default_ord: f64,
    flatten_scalar: bool,
) -> Result<(Value, Ty), LowerError> {
    let (ord, has_ord, ord_str) = resolve_ord(lowerer, ord_arg, default_ord)?;
    let (axis0, axis1, naxis) = parse_axis(axis_arg)?;
    let keepdims = parse_keepdims(keepdims_arg)?;
    let has = lowerer.iconst(Ty::I64, has_ord);
    if naxis == 0 {
        // Whole-array norm -> scalar f64.
        let d = lowerer.new_value(Ty::F64);
        if flatten_scalar {
            lowerer.throwing_call(Some(d), "zap_linalg_vector_norm", vec![a, ord, has]);
        } else {
            lowerer.throwing_call(Some(d), "zap_linalg_norm", vec![a, ord, has, ord_str]);
        }
        return Ok((d, Ty::F64));
    }
    if ndim <= 0 {
        return Err(err(
            "linalg.norm: axis= requires a statically-ranked array operand",
        ));
    }
    let result_rank = ndim - naxis + if keepdims { naxis } else { 0 };
    if result_rank <= 0 {
        // All axes reduced, no keepdims -> scalar.
        let d = lowerer.new_value(Ty::F64);
        lowerer.throwing_call(Some(d), "zap_linalg_norm", vec![a, ord, has, ord_str]);
        return Ok((d, Ty::F64));
    }
    let a0 = lowerer.iconst(Ty::I64, axis0);
    let a1 = lowerer.iconst(Ty::I64, axis1);
    let na = lowerer.iconst(Ty::I64, naxis);
    let kd = lowerer.iconst(Ty::I64, i64::from(keepdims));
    let out = Ty::Array(Dtype::F64, result_rank as u8);
    let d = lowerer.new_value(out);
    lowerer.throwing_call(
        Some(d),
        "zap_linalg_norm_axis",
        vec![a, ord, has, a0, a1, na, kd],
    );
    Ok((d, out))
}

/// The statically-known rank of a `norm`-family operand, or `0` if it is not a
/// ranked array (an `axis` reduction then has no known result rank, #2146).
fn norm_input_rank(t: &Ty) -> Result<i64, LowerError> {
    match t {
        Ty::Array(_, nd) => Ok(i64::from(*nd)),
        _ => Ok(0),
    }
}

/// Lower `lhs @ rhs` by synthesizing the `@` operator expression, reusing the
/// full matmul lowering (NEP-50 dtype promotion, the #1719 complex guard, shape
/// handling). Used by `linalg.matmul`, `tensordot(axes=1)` and `multi_dot` (#2150).
fn lower_matmul_exprs(
    lowerer: &mut FnLower,
    lhs: ast::Expr,
    rhs: ast::Expr,
    span: zapc_syntax::span::Span,
) -> Result<(Value, Ty), LowerError> {
    let e = ast::Expr::Binary {
        op: ast::BinOp::MatMul,
        lhs: Box::new(lhs),
        rhs: Box::new(rhs),
        span,
    };
    lowerer.expr(&e)
}

/// Output rank of an einsum subscripts spec (#2150): the number of index letters
/// after `->`, or — with no `->` — the indices that appear exactly once on the
/// left (NumPy's implicit output). Spaces are ignored.
fn einsum_out_rank(spec: &str) -> usize {
    let spec: String = spec.chars().filter(|c| *c != ' ').collect();
    if let Some(pos) = spec.find("->") {
        spec[pos + 2..]
            .chars()
            .filter(|c| c.is_ascii_lowercase())
            .count()
    } else {
        let mut counts = [0u32; 26];
        for c in spec.chars() {
            if c.is_ascii_lowercase() {
                counts[(c as u8 - b'a') as usize] += 1;
            }
        }
        counts.iter().filter(|&&n| n == 1).count()
    }
}

fn reject_complex(method: &str, t: &Ty) -> Result<(), LowerError> {
    if matches!(t, Ty::Array(Dtype::Complex, _)) {
        return Err(err(format!(
            "linalg.{method}: complex arrays are not yet supported (real kernels only; see #938)"
        )));
    }
    Ok(())
}

/// Build a tuple whose fields are the results of calling each `fns[i]` with the
/// same `call_args` (each a throwing LAPACK hand-off). The element types `elems`
/// give the tuple's struct layout (they need not all be arrays — `lstsq`'s rank
/// field is an `i64`). Mirrors `where`/nonzero's tuple construction.
fn tuple_of_outputs(
    lowerer: &mut FnLower,
    call_args: &[Value],
    elems: &[Ty],
    fns: &[&str],
) -> (Value, Ty) {
    let mut vals = Vec::with_capacity(fns.len());
    for (i, f) in fns.iter().enumerate() {
        let d = lowerer.new_value(elems[i]);
        lowerer.throwing_call(Some(d), f, call_args.to_vec());
        vals.push(d);
    }
    let sid = lowerer.ctx.tuples.borrow_mut().intern(elems.to_vec());
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, v) in vals.into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val: v,
        });
    }
    (dest, Ty::Struct(sid))
}
