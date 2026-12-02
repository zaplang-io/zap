# Golden fixture: integer-math edge cases (#1771). gcd/lcm/factorial/... operate
# on the signed 64-bit domain. gcd(INT64_MIN, 0) == 2**63 is unrepresentable and
# raises ArithmeticError instead of wrapping to a negative value; gcd never
# returns a negative result. A uint64/usize argument above INT64_MAX raises a
# clear ArithmeticError (not a bogus "argument must be non-negative").
import math


def main():
    # gcd(INT64_MIN, 0) == 2**63 overflows the signed domain -> ArithmeticError.
    try:
        print(math.gcd(-9223372036854775807 - 1, 0))
    except ArithmeticError:
        print("gcd_intmin_ae")

    # gcd is always non-negative, and total on representable inputs.
    print("gcd_vals", math.gcd(0, 0), math.gcd(-12, 8), math.gcd(12, 8))

    # A uint64 value above INT64_MAX (here 2**64 - 1) is out of the signed domain:
    # a clear ArithmeticError, not a reinterpreted-negative "non-negative" error.
    uint64 big = uint64(0) - uint64(1)
    try:
        print(math.isqrt(big))
    except ArithmeticError:
        print("isqrt_u64_ae")
    try:
        print(math.gcd(big, big))
    except ArithmeticError:
        print("gcd_u64_ae")

    # In-range unsigned values still work.
    uint64 small = uint64(48)
    print("gcd_u64_ok", math.gcd(small, uint64(36)))
