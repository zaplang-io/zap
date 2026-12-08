# Golden fixture: reading scalar `complex` parts back as float64
# (zaplang-io/zap#2153, decisions/lang/2153-complex-parts.md). `complex` exposes
# `.real` / `.imag` (-> float64), `.conjugate()` and its `.conj()` alias
# (-> complex), `abs(z)` (-> float64 magnitude) and `.angle(deg=False)`
# (-> float64 phase). Covers the signed-zero / inf / nan edges. Angle VALUES are
# asserted in radians, where the axis-aligned `atan2` results are exact f64
# constants; a transcendental degree product is not pinned (only that the `deg=`
# path runs and a positive real is an exact 0.0).
import math

def main():
    auto z = complex(3.0, 4.0)
    print("parts", str(z.real), str(z.imag))  # 3.0 4.0
    print("conj", str(z.conjugate()), str(z.conj()))  # (3-4j) (3-4j)
    print("abs", str(abs(z)))  # 5.0

    # angle in radians at the four axes (exact atan2 values).
    print("ang0", str(complex(1.0, 0.0).angle()))  # 0.0
    print("ang90", str(complex(0.0, 1.0).angle()))  # 1.5707963267948966
    print("ang180", str(complex(-1.0, 0.0).angle()))  # 3.141592653589793
    print("angm90", str(complex(0.0, -1.0).angle()))  # -1.5707963267948966
    # the deg= path runs; a positive real is an exact 0.0 in degrees.
    print("angdeg0", str(complex(5.0, 0.0).angle(deg=True)))  # 0.0

    # signed zero: the conjugate of (3+0j) flips +0 to -0 (rendered -0 by %g),
    # and the parts read the sign of zero straight back.
    print("conjzero", str(complex(3.0, 0.0).conjugate()))  # (3-0j)
    print("sz", str(complex(-0.0, 0.0).real), str(complex(0.0, -0.0).imag))  # -0.0 -0.0

    # inf / nan components read verbatim; |inf + 1j| is inf.
    auto zi = complex(math.inf, math.nan)
    print("infnan", str(zi.real), str(zi.imag))  # inf nan
    print("absinf", str(abs(complex(math.inf, 1.0))))  # inf

    # the parts flow into ordinary float arithmetic (the consumer need).
    print("flow", str(z.real + z.imag))  # 7.0
