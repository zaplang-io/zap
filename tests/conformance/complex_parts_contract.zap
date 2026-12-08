# claim: CPLX-2
# SPEC §4.1 (#2153): a complex value reads its parts back as float64 via
# `.real` / `.imag`; `.conjugate()` (alias `.conj()`) negates the imaginary
# part, `abs(z)` is the float64 magnitude, and `.angle(deg=False)` is the phase
# (radians, degrees when deg=True). Angle values are checked at the axes where
# atan2 is exact; a positive real is an exact 0.0 in degrees.
def main():
    auto z = complex(3.0, 4.0)
    print(str(z.real), str(z.imag))
    print(str(z.conjugate()), str(z.conj()))
    print(str(abs(z)))
    print(str(complex(0.0, 1.0).angle()))
    print(str(complex(-1.0, 0.0).angle()))
    print(str(complex(5.0, 0.0).angle(deg=True)))
