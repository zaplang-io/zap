# Golden fixture: the #1775 surface additions — log(x, base), variadic hypot /
# gcd / lcm, optional perm(n[, k]) and nextafter(x, y[, steps]), and the new
# ulp / fmax / fmin / isnormal / issubnormal / signbit. Integer results print
# directly; float results are checked via isclose so the expected output is
# formatting-independent.
import math


def main():
    # log(x, base).
    if math.isclose(math.log(8.0, 2.0), 3.0):
        print("log_base2")
    if math.isclose(math.log(1000.0, 10.0), 3.0):
        print("log_base10")

    # Variadic hypot (0, 1, and 3 coordinates).
    if math.isclose(math.hypot(), 0.0, abs_tol=1e-12):
        print("hypot0")
    if math.isclose(math.hypot(3.0), 3.0):
        print("hypot1")
    if math.isclose(math.hypot(1.0, 2.0, 2.0), 3.0):
        print("hypot3")

    # Variadic gcd / lcm (0 args -> identity, 1 arg -> |x|, many -> fold).
    print("gcd", math.gcd(), math.gcd(12), math.gcd(12, 8, 4))
    print("lcm", math.lcm(), math.lcm(4, 6, 8))

    # perm(n) == n!, perm(n, k) falling factorial.
    print("perm", math.perm(5), math.perm(5, 2))

    # nextafter with steps.
    if math.nextafter(1.0, 2.0, steps=0) == 1.0:
        print("nextafter0")
    if math.nextafter(1.0, 2.0, steps=2) > math.nextafter(1.0, 2.0):
        print("nextafter_steps")
    try:
        print(math.nextafter(1.0, 2.0, steps=-1))
    except ValueError:
        print("nextafter_neg")

    # ulp.
    if math.isclose(math.ulp(1.0), 2.220446049250313e-16):
        print("ulp_ok")

    # fmax / fmin ignore a single NaN.
    if math.isclose(math.fmax(1.0, 2.0), 2.0) and math.isclose(math.fmax(1.0, math.nan), 1.0):
        print("fmax_ok")
    if math.isclose(math.fmin(1.0, 2.0), 1.0) and math.isclose(math.fmin(math.nan, 2.0), 2.0):
        print("fmin_ok")

    # isnormal / issubnormal / signbit.
    if math.isnormal(1.0) and not math.isnormal(0.0):
        print("isnormal_ok")
    if not math.issubnormal(1.0) and not math.issubnormal(0.0):
        print("issubnormal_ok")
    if math.signbit(-0.0) and not math.signbit(1.0):
        print("signbit_ok")
