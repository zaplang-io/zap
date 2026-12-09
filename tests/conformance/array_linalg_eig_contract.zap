# claim: ARR-19
# SPEC §15 (#928): `import linalg` eigensolvers / least squares / norms / pinv /
# matrix_power. eigvals(a) -> array[complex] (general; conjugate pairs with +imag
# first); eig(a) -> (w, v) eigenvalues + complex eigenvector matrix (#928-eig).
# eigh(a) -> (w ascending, v), eigvalsh(a) -> w (symmetric, real). lstsq(a, b) ->
# (x, residuals, rank, s). norm(a[, ord]) -> f64 (default 2-norm / Frobenius;
# integer/inf ords). pinv(a) via SVD. matrix_power(a, p). Results f64; eigenvector
# / SVD-solution gauge is ambiguous, so this pins the well-defined facts.
import linalg
import math

def main():
    auto ev = linalg.eigvals(array[f64]([[0.0, -1.0], [1.0, 0.0]]))
    print("eigvals", str(ev[0]), str(ev[1]), len(ev))  # (0+1j) (0-1j) 2
    auto ew, evec = linalg.eig(array[f64]([[2.0, 0.0], [0.0, 3.0]]))
    print("eig", str(ew[0]), str(ew[1]), str(evec[0, 0]), str(evec[1, 1]))  # (2+0j) (3+0j) (1+0j) (1+0j)

    auto w, v = linalg.eigh(array[f64]([[2.0, 0.0], [0.0, 3.0]]))
    print("eigh", str(w[0]), str(w[1]), v.shape[0], v.shape[1])  # 2.0 3.0 2 2
    auto wv = linalg.eigvalsh(array[f64]([[2.0, 0.0], [0.0, 3.0]]))
    print("eigvalsh", str(wv[0]), str(wv[1]))  # 2.0 3.0

    auto x, resid, rank, s = linalg.lstsq(
        array[f64]([[1.0, 1.0], [1.0, 2.0], [1.0, 3.0]]),
        array[f64]([6.0, 5.0, 7.0]),
    )
    print("lstsq", len(x), rank, len(resid), len(s))  # 2 2 1 2

    auto vn = array[f64]([3.0, -4.0, 0.0])
    print(
        "norm",
        str(linalg.norm(vn)),
        str(linalg.norm(vn, 1.0)),
        str(linalg.norm(vn, math.inf)),
    )  # 5.0 7.0 4.0

    auto pv = linalg.pinv(array[f64]([[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]]))
    print("pinv", pv.shape[0], pv.shape[1], str(pv[0, 0]))  # 2 3 1.0

    auto mp = linalg.matrix_power(array[f64]([[2.0, 0.0], [0.0, 1.0]]), 3)
    print("mpow", str(mp[0, 0]), str(mp[1, 1]))  # 8.0 1.0

    # eig eigenvector invariant (#938): numpy.linalg.eig returns (w, v) with
    # `a @ v[:, j] == w[j] * v[:, j]` — now checkable in-language because complex
    # `@` exists. A = [[0, -1], [1, 0]] has the conjugate pair ±i, so this exercises
    # the dgeev conjugate-pair unpacking. The eigenvalue set and well-defined scalar
    # facts are pinned above; raw eigenvector values are gauge-ambiguous, so pin the
    # residual |A v - v Λ| (to fp tolerance) rather than the vectors. A @ v is a real
    # matrix times a complex matrix (promotes to complex).
    auto A = array[f64]([[0.0, -1.0], [1.0, 0.0]])
    auto ew2, ev = linalg.eig(A)
    auto Av = A @ ev
    auto r00 = Av[0, 0] - ew2[0] * ev[0, 0]
    auto r10 = Av[1, 0] - ew2[0] * ev[1, 0]
    auto r01 = Av[0, 1] - ew2[1] * ev[0, 1]
    auto r11 = Av[1, 1] - ew2[1] * ev[1, 1]
    auto resid = abs(r00) + abs(r10) + abs(r01) + abs(r11)
    print("eig_invariant", resid < 1e-9)  # True
