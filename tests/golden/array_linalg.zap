# Merged golden for the stdlib(linalg) Python-parity epic (#2132).
# One compile+link+run; each case prints a `== case: <stem> ==` banner (sorted)
# before its own output so a diff localizes to the case. Values are pinned
# against numpy.linalg (readback, not just lowering). Gauge-ambiguous outputs
# (svd U/Vh signs, eigenvectors) are avoided; only well-defined facts are pinned.
#
# Covers: det stability (#2135); norm ord=0/NaN/empty (#2136); lstsq default
# cutoff + pinv options (#2137); empty matrices (#2138); LinAlgError + non-finite
# (#2139); integer matrix_power exactness (#2142); slogdet/matrix_rank/cond/
# trace/diagonal/svdvals (#2148).
import linalg
import math

# #2358: a tolerance check for the stacked decompositions whose exact last bits
# are provider-dependent (QR reconstruction, SVD values, pinv); prints a bool so
# the golden is deterministic across BLAS/LAPACK providers.
def approx(f64 x, f64 y) -> bool:
    return abs(x - y) < 1e-9

def cond_diag():
    print("== case: cond_diag ==")
    # 2-norm condition number of diag(4, 1) is 4.0.
    auto a = array[f64]([[4.0, 0.0], [0.0, 1.0]])
    print(str(linalg.cond(a)))

def det_basic():
    print("== case: det_basic ==")
    print(str(linalg.det(array[f64]([[1.0, 2.0], [3.0, 4.0]]))))
    print(str(linalg.det(array[f64]([[2.0, 0.0], [0.0, 4.0]]))))

def det_stable_big():
    print("== case: det_stable_big ==")
    # Big pivots first: the naive running product overflowed to inf (#2135).
    auto a = array[f64](
        [
            [1e200, 0.0, 0.0, 0.0],
            [0.0, 1e200, 0.0, 0.0],
            [0.0, 0.0, 1e-200, 0.0],
            [0.0, 0.0, 0.0, 1e-200],
        ],
    )
    print(str(linalg.det(a)))

def det_stable_small():
    print("== case: det_stable_small ==")
    # Small pivots first: the naive product underflowed to 0.0 (#2135).
    auto a = array[f64](
        [
            [1e-200, 0.0, 0.0, 0.0],
            [0.0, 1e-200, 0.0, 0.0],
            [0.0, 0.0, 1e200, 0.0],
            [0.0, 0.0, 0.0, 1e200],
        ],
    )
    print(str(linalg.det(a)))

def diagonal_main():
    print("== case: diagonal_main ==")
    auto d = linalg.diagonal(array[i64]([[1, 2], [3, 4]]))
    print(len(d), str(d[0]), str(d[1]))
    auto o = linalg.diagonal(array[f64]([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]), 1)
    print(len(o), str(o[0]), str(o[1]))

def empty_det():
    print("== case: empty_det ==")
    auto a = zeros[f64]((0, 0))
    print(str(linalg.det(a)))

def empty_eigvalsh():
    print("== case: empty_eigvalsh ==")
    auto a = zeros[f64]((0, 0))
    print(len(linalg.eigvalsh(a)))

def empty_inv():
    print("== case: empty_inv ==")
    auto iv = linalg.inv(zeros[f64]((0, 0)))
    print(iv.shape[0], iv.shape[1])

def empty_pinv():
    print("== case: empty_pinv ==")
    auto p = linalg.pinv(zeros[f64]((0, 3)))
    print(p.shape[0], p.shape[1])

def empty_svd():
    print("== case: empty_svd ==")
    auto u, s, vt = linalg.svd(zeros[f64]((0, 0)))
    print(u.shape[0], u.shape[1], len(s), vt.shape[0], vt.shape[1])

def err_nonfinite_eig():
    print("== case: err_nonfinite_eig ==")
    try:
        auto w = linalg.eigvals(array[f64]([[math.nan, 0.0], [0.0, 1.0]]))
        print(str(w[0]))
    except linalg.LinAlgError:
        print("rejected-nan")

def err_singular_la():
    print("== case: err_singular_la ==")
    try:
        auto x = linalg.inv(array[f64]([[1.0, 2.0], [2.0, 4.0]]))
        print(str(x[0, 0]))
    except linalg.LinAlgError:
        print("singular-la")

def err_singular_val():
    print("== case: err_singular_val ==")
    # LinAlgError subclasses ValueError, so the #926 handler still catches it.
    try:
        auto x = linalg.inv(array[f64]([[1.0, 2.0], [2.0, 4.0]]))
        print(str(x[0, 0]))
    except ValueError:
        print("singular-val")

def lstsq_default():
    print("== case: lstsq_default ==")
    # NumPy 2.0 default cutoff eps*max(M,N): rank 1, x = [1, 0] (#2137).
    auto x, resid, rank, s = linalg.lstsq(
        array[f64]([[1.0, 0.0], [0.0, 3e-16]]),
        array[f64]([1.0, 1.0]),
    )
    print(rank, str(x[0]), str(x[1]))

def mpow_f64():
    print("== case: mpow_f64 ==")
    auto m = linalg.matrix_power(array[f64]([[2.0, 0.0], [0.0, 1.0]]), 3)
    print(str(m[0, 0]), str(m[1, 1]))

def mpow_int_exact():
    print("== case: mpow_int_exact ==")
    # Exact integer result (#2142): f64 would give 16677181699666568.
    auto p = linalg.matrix_power(array[i64]([[3, 0], [0, 1]]), 34)
    print(str(p[0, 0]), str(p[1, 1]))

def mpow_int_neg_raises():
    print("== case: mpow_int_neg_raises ==")
    try:
        auto p = linalg.matrix_power(array[i64]([[3, 0], [0, 1]]), -1)
        print(str(p[0, 0]))
    except linalg.LinAlgError:
        print("int-neg-raises")

def norm_matrix_nan():
    print("== case: norm_matrix_nan ==")
    auto a = array[f64]([[math.nan, 1.0], [1.0, 1.0]])
    print(str(linalg.norm(a, 1.0)))

def norm_ord0():
    print("== case: norm_ord0 ==")
    print(str(linalg.norm(array[f64]([3.0, 4.0, 0.0]), 0.0)))

def norm_vec_empty_inf():
    print("== case: norm_vec_empty_inf ==")
    try:
        print(str(linalg.norm(array[f64]([]), math.inf)))
    except linalg.LinAlgError:
        print("empty-inf-raises")

def norm_vec_nan():
    print("== case: norm_vec_nan ==")
    print(str(linalg.norm(array[f64]([math.nan, 1.0]), math.inf)))

def pinv_hermitian():
    print("== case: pinv_hermitian ==")
    # pinv of diag(2, 4) via the hermitian path is diag(0.5, 0.25).
    auto p = linalg.pinv(array[f64]([[2.0, 0.0], [0.0, 4.0]]), hermitian=True)
    print(str(p[0, 0]), str(p[1, 1]))

def rank_deficient():
    print("== case: rank_deficient ==")
    print(str(linalg.matrix_rank(array[f64]([[1.0, 2.0], [2.0, 4.0]]))))

def rank_full():
    print("== case: rank_full ==")
    print(str(linalg.matrix_rank(array[f64]([[3.0, 4.0], [1.0, 2.0]]))))

def slogdet_basic():
    print("== case: slogdet_basic ==")
    auto sign, logabs = linalg.slogdet(array[f64]([[3.0, 4.0], [1.0, 2.0]]))
    print(str(sign), str(logabs))

def svdvals_basic():
    print("== case: svdvals_basic ==")
    auto s = linalg.svdvals(array[f64]([[3.0, 0.0], [0.0, 2.0]]))
    print(len(s), str(s[0]), str(s[1]))

def trace_int():
    print("== case: trace_int ==")
    print(str(linalg.trace(array[i64]([[1, 2], [3, 4]]))))

def trace_offset():
    print("== case: trace_offset ==")
    print(str(linalg.trace(array[f64]([[1.0, 2.0], [3.0, 4.0]]), 1)))

def cholesky_upper():
    print("== case: cholesky_upper ==")
    # cholesky(upper=True) is the upper factor U = Lᵀ (#2144).
    auto u = linalg.cholesky(array[f64]([[4.0, 2.0], [2.0, 5.0]]), upper=True)
    print(str(u[0, 0]), str(u[0, 1]), str(u[1, 0]), str(u[1, 1]))

def eigh_uplo_lower():
    print("== case: eigh_uplo_lower ==")
    # Non-symmetric input: UPLO="L" mirrors the lower triangle -> diag(2, 3).
    auto w = linalg.eigvalsh(array[f64]([[2.0, 9.0], [0.0, 3.0]]), UPLO="L")
    print(str(w[0]), str(w[1]))

def eigh_uplo_upper():
    print("== case: eigh_uplo_upper ==")
    # UPLO="U" mirrors the upper triangle -> [[2, 9], [9, 3]].
    auto w = linalg.eigvalsh(array[f64]([[2.0, 9.0], [0.0, 3.0]]), UPLO="U")
    print(str(w[0]), str(w[1]))

def svd_full_rect():
    print("== case: svd_full_rect ==")
    # Default full_matrices=True (#2144): U (3,3), S (2,), Vt (2,2).
    auto u, s, vt = linalg.svd(array[f64]([[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]]))
    print(u.shape[0], u.shape[1], len(s), vt.shape[0], vt.shape[1])

def svd_reduced_rect():
    print("== case: svd_reduced_rect ==")
    auto u, s, vt = linalg.svd(
        array[f64]([[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]]),
        full_matrices=False,
    )
    print(u.shape[0], u.shape[1], len(s), vt.shape[0], vt.shape[1])

def matrix_norm_fro():
    print("== case: matrix_norm_fro ==")
    print(str(linalg.matrix_norm(array[f64]([[3.0, 4.0], [6.0, 8.0]]))))

def norm_axis_cols():
    print("== case: norm_axis_cols ==")
    auto r = linalg.norm(array[f64]([[3.0, 4.0], [6.0, 8.0]]), axis=0)
    print(len(r), str(r[0]), str(r[1]))

def norm_axis_rows():
    print("== case: norm_axis_rows ==")
    auto r = linalg.norm(array[f64]([[3.0, 4.0], [6.0, 8.0]]), axis=1)
    print(len(r), str(r[0]), str(r[1]))

def norm_fro_str():
    print("== case: norm_fro_str ==")
    print(str(linalg.norm(array[f64]([[3.0, 4.0], [6.0, 8.0]]), "fro")))

def norm_keepdims():
    print("== case: norm_keepdims ==")
    auto r = linalg.norm(array[f64]([[3.0, 4.0], [6.0, 8.0]]), axis=1, keepdims=True)
    print(r.shape[0], r.shape[1], str(r[0, 0]), str(r[1, 0]))

def norm_nuc_str():
    print("== case: norm_nuc_str ==")
    print(str(linalg.norm(array[f64]([[3.0, 4.0], [6.0, 8.0]]), "nuc")))

def vector_norm_flat():
    print("== case: vector_norm_flat ==")
    print(str(linalg.vector_norm(array[f64]([[3.0, 4.0], [6.0, 8.0]]))))

def cross_basis():
    print("== case: cross_basis ==")
    auto r = linalg.cross(array[f64]([1.0, 0.0, 0.0]), array[f64]([0.0, 1.0, 0.0]))
    print(str(r[0]), str(r[1]), str(r[2]))

def einsum_matmul():
    print("== case: einsum_matmul ==")
    auto m = array[f64]([[1.0, 2.0], [3.0, 4.0]])
    auto r = linalg.einsum("ij,jk->ik", m, m)
    print(str(r[0, 0]), str(r[0, 1]), str(r[1, 0]), str(r[1, 1]))

def einsum_sum():
    print("== case: einsum_sum ==")
    print(str(linalg.einsum("ij->", array[f64]([[1.0, 2.0], [3.0, 4.0]]))))

def einsum_trace():
    print("== case: einsum_trace ==")
    print(str(linalg.einsum("ii->", array[f64]([[1.0, 2.0], [3.0, 4.0]]))))

def einsum_transpose():
    print("== case: einsum_transpose ==")
    auto r = linalg.einsum("ij->ji", array[f64]([[1.0, 2.0], [3.0, 4.0]]))
    print(str(r[0, 0]), str(r[0, 1]), str(r[1, 0]), str(r[1, 1]))

def inner_2d():
    print("== case: inner_2d ==")
    auto r = linalg.inner(
        array[f64]([[1.0, 2.0], [3.0, 4.0]]),
        array[f64]([[1.0, 0.0], [0.0, 1.0]]),
    )
    print(str(r[0, 0]), str(r[0, 1]), str(r[1, 0]), str(r[1, 1]))

def kron_2d():
    print("== case: kron_2d ==")
    auto r = linalg.kron(
        array[f64]([[1.0, 0.0], [0.0, 1.0]]),
        array[f64]([[1.0, 2.0], [3.0, 4.0]]),
    )
    print(r.shape[0], r.shape[1], str(r[0, 0]), str(r[2, 2]), str(r[0, 2]))

def matmul_2d():
    print("== case: matmul_2d ==")
    auto m = array[f64]([[1.0, 2.0], [3.0, 4.0]])
    auto r = linalg.matmul(m, m)
    print(str(r[0, 0]), str(r[0, 1]), str(r[1, 0]), str(r[1, 1]))

def matrix_transpose_2d():
    print("== case: matrix_transpose_2d ==")
    auto r = linalg.matrix_transpose(array[f64]([[1.0, 2.0], [3.0, 4.0]]))
    print(str(r[0, 0]), str(r[0, 1]), str(r[1, 0]), str(r[1, 1]))

def multi_dot_chain():
    print("== case: multi_dot_chain ==")
    auto i2 = array[f64]([[1.0, 0.0], [0.0, 1.0]])
    auto m = array[f64]([[1.0, 2.0], [3.0, 4.0]])
    auto r = linalg.multi_dot([i2, i2, m])
    print(str(r[0, 0]), str(r[0, 1]), str(r[1, 0]), str(r[1, 1]))

def outer_vec():
    print("== case: outer_vec ==")
    auto r = linalg.outer(array[f64]([1.0, 2.0]), array[f64]([3.0, 4.0]))
    print(str(r[0, 0]), str(r[0, 1]), str(r[1, 0]), str(r[1, 1]))

def tensordot_axes1():
    print("== case: tensordot_axes1 ==")
    auto m = array[f64]([[1.0, 2.0], [3.0, 4.0]])
    auto r = linalg.tensordot(m, m, 1)
    print(str(r[0, 0]), str(r[1, 1]))

def tensordot_axes2():
    print("== case: tensordot_axes2 ==")
    auto a = array[f64]([[1.0, 2.0], [3.0, 4.0]])
    auto b = array[f64]([[1.0, 1.0], [1.0, 1.0]])
    print(str(linalg.tensordot(a, b, 2)))

def tensorinv_mat():
    print("== case: tensorinv_mat ==")
    auto r = linalg.tensorinv(array[f64]([[2.0, 0.0], [0.0, 4.0]]), 1)
    print(str(r[0, 0]), str(r[1, 1]))

def tensorsolve_mat():
    print("== case: tensorsolve_mat ==")
    auto r = linalg.tensorsolve(
        array[f64]([[2.0, 0.0], [0.0, 4.0]]),
        array[f64]([6.0, 8.0]),
    )
    print(len(r), str(r[0]), str(r[1]))

def vdot_flat():
    print("== case: vdot_flat ==")
    print(
        str(
            linalg.vdot(
                array[f64]([[1.0, 2.0], [3.0, 4.0]]),
                array[f64]([[1.0, 1.0], [1.0, 1.0]]),
            ),
        ),
    )

def vecdot_2d():
    print("== case: vecdot_2d ==")
    auto r = linalg.vecdot(
        array[f64]([[1.0, 2.0], [3.0, 4.0]]),
        array[f64]([[1.0, 1.0], [1.0, 1.0]]),
    )
    print(len(r), str(r[0]), str(r[1]))

def batched_det():
    print("== case: batched_det ==")
    auto a = array[f64]([[[1.0, 0.0], [0.0, 2.0]], [[2.0, 0.0], [0.0, 4.0]]])
    auto d = linalg.det(a)
    print(len(d), str(d[0]), str(d[1]))

def batched_inv():
    print("== case: batched_inv ==")
    auto a = array[f64]([[[1.0, 0.0], [0.0, 2.0]], [[2.0, 0.0], [0.0, 4.0]]])
    auto iv = linalg.inv(a)
    print(
        iv.ndim,
        str(iv[0, 0, 0]),
        str(iv[0, 1, 1]),
        str(iv[1, 0, 0]),
        str(iv[1, 1, 1]),
    )

def batched_matmul():
    print("== case: batched_matmul ==")
    auto a = array[f64]([[[1.0, 0.0], [0.0, 2.0]], [[2.0, 0.0], [0.0, 4.0]]])
    auto r = a @ a
    print(r.ndim, str(r[0, 0, 0]), str(r[0, 1, 1]), str(r[1, 0, 0]), str(r[1, 1, 1]))

# --- #2358: general matmul broadcasting + the remaining stacked solvers -------

def stacked_cholesky():
    print("== case: stacked_cholesky ==")
    # A stack of diagonal SPD matrices -> per-matrix lower factors (exact sqrts).
    auto a = array[f64]([[[4.0, 0.0], [0.0, 9.0]], [[16.0, 0.0], [0.0, 25.0]]])
    auto l = linalg.cholesky(a)
    print(l.ndim, str(l[0, 0, 0]), str(l[0, 1, 1]), str(l[1, 0, 0]), str(l[1, 1, 1]))

def stacked_eig_shape():
    print("== case: stacked_eig_shape ==")
    # eig over a (2,3,3) stack: w is (2,3) complex, v is (2,3,3) complex.
    auto a = array[f64](
        [
            [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 3.0]],
            [[2.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 4.0]],
        ],
    )
    auto w, v = linalg.eig(a)
    print(w.ndim, w.shape[0], w.shape[1], v.ndim, v.shape[0], v.shape[1], v.shape[2])

def stacked_eigh():
    print("== case: stacked_eigh ==")
    # Symmetric stack -> ascending eigenvalues per matrix (deterministic).
    auto a = array[f64]([[[2.0, 0.0], [0.0, 5.0]], [[7.0, 0.0], [0.0, 1.0]]])
    auto w, v = linalg.eigh(a)
    print(w.ndim, v.ndim, str(w[0, 0]), str(w[0, 1]), str(w[1, 0]), str(w[1, 1]))

def stacked_eigvals_shape():
    print("== case: stacked_eigvals_shape ==")
    auto a = array[f64](
        [
            [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 3.0]],
            [[2.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 4.0]],
        ],
    )
    auto w = linalg.eigvals(a)
    print(w.ndim, w.shape[0], w.shape[1])

def stacked_eigvalsh():
    print("== case: stacked_eigvalsh ==")
    auto a = array[f64]([[[2.0, 0.0], [0.0, 5.0]], [[7.0, 0.0], [0.0, 1.0]]])
    auto w = linalg.eigvalsh(a)
    print(w.ndim, str(w[0, 0]), str(w[0, 1]), str(w[1, 0]), str(w[1, 1]))

def stacked_err_chol_notpd():
    print("== case: stacked_err_chol_notpd ==")
    # The second slice is not positive definite -> LinAlgError.
    try:
        auto a = array[f64]([[[1.0, 0.0], [0.0, 1.0]], [[1.0, 2.0], [2.0, 1.0]]])
        auto l = linalg.cholesky(a)
        print(str(l[0, 0, 0]))
    except linalg.LinAlgError:
        print("chol-notpd")

def stacked_err_matmul_bcast():
    print("== case: stacked_err_matmul_bcast ==")
    # Leading dims 2 and 3 are not broadcastable -> ValueError.
    try:
        auto a = array[f64]([[[1.0, 0.0], [0.0, 1.0]], [[1.0, 0.0], [0.0, 1.0]]])
        auto b = array[f64](
            [
                [[1.0, 0.0], [0.0, 1.0]],
                [[1.0, 0.0], [0.0, 1.0]],
                [[1.0, 0.0], [0.0, 1.0]],
            ],
        )
        auto r = a @ b
        print(str(r[0, 0, 0]))
    except ValueError:
        print("matmul-bcast-raises")

def stacked_err_solve_mismatch():
    print("== case: stacked_err_solve_mismatch ==")
    # b's last axis (3) does not match a's M (2) -> ValueError.
    try:
        auto a = array[f64]([[[2.0, 0.0], [0.0, 4.0]], [[1.0, 0.0], [0.0, 5.0]]])
        auto b = array[f64]([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]])
        auto x = linalg.solve(a, b)
        print(str(x[0, 0]))
    except ValueError:
        print("solve-mismatch")

def stacked_err_solve_singular():
    print("== case: stacked_err_solve_singular ==")
    # The second slice is singular -> LinAlgError.
    try:
        auto a = array[f64]([[[2.0, 0.0], [0.0, 4.0]], [[1.0, 2.0], [2.0, 4.0]]])
        auto b = array[f64]([[2.0, 8.0], [1.0, 1.0]])
        auto x = linalg.solve(a, b)
        print(str(x[0, 0]))
    except linalg.LinAlgError:
        print("solve-singular")

def stacked_matmul_bcast2d():
    print("== case: stacked_matmul_bcast2d ==")
    # A (2,2,2) stack times a single 2-D matrix (2*I) broadcast against it.
    auto a = array[f64]([[[1.0, 0.0], [0.0, 2.0]], [[3.0, 0.0], [0.0, 4.0]]])
    auto b = array[f64]([[2.0, 0.0], [0.0, 2.0]])
    auto r = a @ b
    print(r.ndim, str(r[0, 0, 0]), str(r[0, 1, 1]), str(r[1, 0, 0]), str(r[1, 1, 1]))

def stacked_matmul_leaddim():
    print("== case: stacked_matmul_leaddim ==")
    # Leading dim 1 broadcasts against 3.
    auto a = array[f64]([[[2.0, 0.0], [0.0, 3.0]]])
    auto b = array[f64](
        [[[1.0, 0.0], [0.0, 1.0]], [[1.0, 0.0], [0.0, 1.0]], [[1.0, 0.0], [0.0, 1.0]]],
    )
    auto r = a @ b
    print(r.ndim, r.shape[0], str(r[0, 0, 0]), str(r[2, 1, 1]))

def stacked_matmul_vec():
    print("== case: stacked_matmul_vec ==")
    # A (2,2,2) stack times a 1-D vector -> (2,2) (the column axis is dropped).
    auto a = array[f64]([[[1.0, 0.0], [0.0, 2.0]], [[3.0, 0.0], [0.0, 4.0]]])
    auto v = array[f64]([1.0, 1.0])
    auto r = a @ v
    print(r.ndim, str(r[0, 0]), str(r[0, 1]), str(r[1, 0]), str(r[1, 1]))

def stacked_matrix_power_f64():
    print("== case: stacked_matrix_power_f64 ==")
    auto a = array[f64]([[[2.0, 0.0], [0.0, 1.0]], [[1.0, 0.0], [0.0, 3.0]]])
    auto p = linalg.matrix_power(a, 3)
    print(p.ndim, str(p[0, 0, 0]), str(p[0, 1, 1]), str(p[1, 0, 0]), str(p[1, 1, 1]))

def stacked_matrix_power_int():
    print("== case: stacked_matrix_power_int ==")
    # Integer stack stays exact (dtype preserved through the slice).
    auto a = array[i64]([[[3, 0], [0, 1]], [[2, 0], [0, 1]]])
    auto p = linalg.matrix_power(a, 4)
    print(str(p[0, 0, 0]), str(p[0, 1, 1]), str(p[1, 0, 0]), str(p[1, 1, 1]))

def stacked_pinv():
    print("== case: stacked_pinv ==")
    # pinv of a stack of diagonals -> reciprocals per matrix.
    auto a = array[f64]([[[2.0, 0.0], [0.0, 4.0]], [[1.0, 0.0], [0.0, 5.0]]])
    auto p = linalg.pinv(a)
    print(
        p.ndim,
        approx(p[0, 0, 0], 0.5),
        approx(p[0, 1, 1], 0.25),
        approx(p[1, 0, 0], 1.0),
        approx(p[1, 1, 1], 0.2),
    )

def stacked_qr_recon():
    print("== case: stacked_qr_recon ==")
    # QR per matrix, then Q @ R reconstructs the input (gauge-invariant check,
    # and it exercises the broadcast matmul over the stacked Q and R).
    auto a = array[f64]([[[1.0, 2.0], [3.0, 4.0]], [[2.0, 0.0], [1.0, 3.0]]])
    auto q, r = linalg.qr(a)
    auto recon = q @ r
    print(
        recon.ndim,
        approx(recon[0, 0, 0], 1.0),
        approx(recon[0, 0, 1], 2.0),
        approx(recon[0, 1, 0], 3.0),
        approx(recon[0, 1, 1], 4.0),
        approx(recon[1, 0, 0], 2.0),
        approx(recon[1, 1, 1], 3.0),
    )

def stacked_solve_bcast_a():
    print("== case: stacked_solve_bcast_a ==")
    # A single 2-D `a` broadcast against a stack of RHS matrices.
    auto a = array[f64]([[2.0, 0.0], [0.0, 4.0]])
    auto b = array[f64]([[[2.0], [4.0]], [[4.0], [8.0]], [[6.0], [12.0]]])
    auto x = linalg.solve(a, b)
    print(x.ndim, x.shape[0], str(x[0, 0, 0]), str(x[1, 1, 0]), str(x[2, 0, 0]))

def stacked_solve_matrix():
    print("== case: stacked_solve_matrix ==")
    auto a = array[f64]([[[2.0, 0.0], [0.0, 4.0]], [[1.0, 0.0], [0.0, 5.0]]])
    auto b = array[f64]([[[2.0], [8.0]], [[3.0], [10.0]]])
    auto x = linalg.solve(a, b)
    print(x.ndim, str(x[0, 0, 0]), str(x[0, 1, 0]), str(x[1, 0, 0]), str(x[1, 1, 0]))

def stacked_solve_vectors():
    print("== case: stacked_solve_vectors ==")
    # b is a stack of vectors (b.ndim == a.ndim - 1) -> x is (2,2).
    auto a = array[f64]([[[2.0, 0.0], [0.0, 4.0]], [[1.0, 0.0], [0.0, 5.0]]])
    auto b = array[f64]([[2.0, 8.0], [1.0, 10.0]])
    auto x = linalg.solve(a, b)
    print(x.ndim, str(x[0, 0]), str(x[0, 1]), str(x[1, 0]), str(x[1, 1]))

def stacked_svd_vals():
    print("== case: stacked_svd_vals ==")
    # Singular values are gauge-invariant (descending) -> pin them per matrix.
    auto a = array[f64]([[[3.0, 0.0], [0.0, 2.0]], [[5.0, 0.0], [0.0, 1.0]]])
    auto u, s, vt = linalg.svd(a)
    print(
        u.ndim,
        s.ndim,
        vt.ndim,
        approx(s[0, 0], 3.0),
        approx(s[0, 1], 2.0),
        approx(s[1, 0], 5.0),
        approx(s[1, 1], 1.0),
    )

def main():
    batched_det()
    batched_inv()
    batched_matmul()
    cholesky_upper()
    cond_diag()
    cross_basis()
    det_basic()
    det_stable_big()
    det_stable_small()
    diagonal_main()
    eigh_uplo_lower()
    eigh_uplo_upper()
    einsum_matmul()
    einsum_sum()
    einsum_trace()
    einsum_transpose()
    empty_det()
    empty_eigvalsh()
    empty_inv()
    empty_pinv()
    empty_svd()
    err_nonfinite_eig()
    err_singular_la()
    err_singular_val()
    inner_2d()
    kron_2d()
    lstsq_default()
    matmul_2d()
    matrix_norm_fro()
    matrix_transpose_2d()
    mpow_f64()
    mpow_int_exact()
    mpow_int_neg_raises()
    multi_dot_chain()
    norm_axis_cols()
    norm_axis_rows()
    norm_fro_str()
    norm_keepdims()
    norm_matrix_nan()
    norm_nuc_str()
    norm_ord0()
    norm_vec_empty_inf()
    norm_vec_nan()
    outer_vec()
    pinv_hermitian()
    rank_deficient()
    rank_full()
    slogdet_basic()
    stacked_cholesky()
    stacked_eig_shape()
    stacked_eigh()
    stacked_eigvals_shape()
    stacked_eigvalsh()
    stacked_err_chol_notpd()
    stacked_err_matmul_bcast()
    stacked_err_solve_mismatch()
    stacked_err_solve_singular()
    stacked_matmul_bcast2d()
    stacked_matmul_leaddim()
    stacked_matmul_vec()
    stacked_matrix_power_f64()
    stacked_matrix_power_int()
    stacked_pinv()
    stacked_qr_recon()
    stacked_solve_bcast_a()
    stacked_solve_matrix()
    stacked_solve_vectors()
    stacked_svd_vals()
    svd_full_rect()
    svd_reduced_rect()
    svdvals_basic()
    tensordot_axes1()
    tensordot_axes2()
    tensorinv_mat()
    tensorsolve_mat()
    trace_int()
    trace_offset()
    vdot_flat()
    vecdot_2d()
    vector_norm_flat()
