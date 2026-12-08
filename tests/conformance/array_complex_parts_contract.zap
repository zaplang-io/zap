# claim: ARR-26
# SPEC §15 (#2153): array[complex] reads its parts back as array[f64] of the
# same shape via `.real` / `.imag` (fresh copies, not writable views),
# `.angle(deg=False)` is the per-element phase, and on a real-dtype array
# `.real` is the array itself while `.imag` is a zeros array of the same dtype.
def main():
    auto a = array[complex]([complex(3.0, 4.0), complex(0.0, -5.0)])
    print(str(a.real[0]), str(a.imag[1]))
    print(str(a.conjugate()[0]))
    auto ph = array[complex]([complex(1.0, 0.0), complex(0.0, 1.0)]).angle()
    print(str(ph[0]), str(ph[1]))
    auto r = array[f64]([1.5, -2.5])
    print(str(r.real[1]), str(r.imag[0]))
