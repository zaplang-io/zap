# claim: ARR-20
# SPEC §15 (#938): the dense complex128 array dtype `array[complex]`. Each element
# is a (re, im) f64 pair; `a[i]` yields a complex scalar. Construction accepts
# complex and promoted real/int literals. Element-wise + - * / (array⊗array and
# array⊗scalar, real or complex), unary neg, `.conj()` (-> complex array) and
# `.abs()` (-> f64 magnitudes), whole-array sum, and real⊗complex promotion all
# operate element-wise. #938 completes the surface: `==`/`!=` (-> array[bool]),
# `prod`/`mean` (full + axis), `sum`/`prod`/`mean(axis=)`, and `@`/`dot` (1-D dot
# and 2-D matmul). (complex is a value element / array dtype, not a dict/set key.)

def main():
    auto a = array[complex]([complex(3.0, 4.0), complex(0.0, -5.0)])
    auto b = array[complex]([complex(0.0, 1.0), complex(1.0, 0.0)])
    print("idx", str(a[0]), str(a[1]), len(a))  # (3+4j) (0-5j) 2
    print("mul", str((a * b)[0]))  # (-4+3j)
    print("abs", str(a.abs()[0]), str(a.abs()[1]))  # 5.0 5.0
    print("conj", str(a.conj()[0]))  # (3-4j)
    print("sum", str(sum(a)))  # (3-1j)

    auto r = array[complex]([2.0, 3.0])
    print("mix", str((r + a)[0]))  # (5+4j)

    # equality / inequality -> array[bool]; a bool element reads back as 0/1, so
    # observe the mask through its True-count (`.sum()`), which is unambiguous.
    print("eq", (a == a).sum(), (a == b).sum())  # 2 0
    print("ne", (a != b).sum())  # 2
    print("eqs", (a == complex(3.0, 4.0)).sum())  # 1

    # whole-array prod / mean -> a scalar complex.
    print("prod", str(a.prod()))  # (20-15j)
    print("mean", str(a.mean()))  # (1.5-0.5j)

    # 1-D dot / `@` -> a scalar complex (no conjugation; np.dot / `@` semantics).
    print("dot", str(a @ b), str(dot(a, b)))  # (-4-2j) (-4-2j)

    # 2-D matrix product. m = [[1, i], [-i, 1]] is Hermitian; m @ m = [[2, 2i], [-2i, 2]].
    auto m = array[complex](
        [
            [complex(1.0, 0.0), complex(0.0, 1.0)],
            [complex(0.0, -1.0), complex(1.0, 0.0)],
        ],
    )
    auto mm = m @ m
    print("mm", str(mm[0, 0]), str(mm[0, 1]), str(mm[1, 0]), str(mm[1, 1]))  # (2+0j) (0+2j) (0-2j) (2+0j)

    # axis reductions over m (sum/prod/mean down the columns, axis=0).
    auto s0 = m.sum(axis=0)
    print("sum0", str(s0[0]), str(s0[1]))  # (1-1j) (1+1j)
    auto p0 = m.prod(axis=0)
    print("prod0", str(p0[0]), str(p0[1]))  # (0-1j) (0+1j)
    auto mn0 = m.mean(axis=0)
    print("mean0", str(mn0[0]), str(mn0[1]))  # (0.5-0.5j) (0.5+0.5j)
