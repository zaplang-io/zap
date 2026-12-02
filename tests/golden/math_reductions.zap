# Golden fixture: reduction iterable acceptance (#1774) and correct numerics for
# the hard inputs (#1772). fsum/dist/prod/sumprod accept int lists, tuples,
# sets, ranges, generator expressions and empty literals; fsum/dist return
# float64, prod is element-typed, sumprod accepts mixed int/float. The special
# and catastrophic-cancellation values match CPython. Labels / ints / bools keep
# the expected output independent of float formatting.
import math


def main():
    # --- #1774: iterable acceptance ---
    if math.isclose(math.fsum([1, 2, 3]), 6.0):            # int list -> float
        print("fsum_intlist")
    if math.isclose(math.dist([0, 0], [3, 4]), 5.0):       # int coords -> float
        print("dist_intlist")
    if math.isclose(math.fsum((1.0, 2.0, 3.0)), 6.0):      # tuple
        print("fsum_tuple")
    print("prod_set", math.prod({1, 2, 3}))                # set of ints -> int
    print("prod_range", math.prod(range(1, 5)))            # range -> int
    if math.isclose(math.fsum(x * 0.1 for x in range(10)), 4.5):  # generator expr
        print("fsum_genexpr")
    if math.isclose(math.fsum([]), 0.0, abs_tol=1e-12):    # empty -> 0.0
        print("fsum_empty")
    print("prod_empty", math.prod([]))                     # empty -> 1
    print("prod_start", math.prod([1, 2], start=10))       # keyword-only start -> 20
    if math.isclose(math.prod([1.0, 2.0], start=3.0), 6.0):  # float start
        print("prod_start_float")
    if math.isclose(math.sumprod([1, 2, 3], [0.5, 0.5, 0.5]), 3.0):  # mixed int/float
        print("sumprod_mixed")

    # --- #1772: correct numerics for hard inputs ---
    if math.isinf(math.fsum([1.0, math.inf])):             # finite + inf -> inf
        print("fsum_inf")
    if math.fsum([1e16, 1.0, 1e-16]) > 1e16:               # half-even rounding keeps the +1
        print("fsum_halfeven")
    if math.isclose(math.fsum([0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1]), 1.0):
        print("fsum_tenths")
    if math.isclose(math.dist([1e200], [0.0]), 1e200):     # no spurious overflow
        print("dist_big")
    if math.isclose(math.dist([1e-200], [0.0]), 1e-200):   # no spurious underflow
        print("dist_tiny")
    if math.isinf(math.dist([math.inf, math.nan], [0.0, 0.0])):  # inf dominates nan
        print("dist_inf")
    auto xs = [0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1]
    auto ones = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]
    if math.isclose(math.sumprod(xs, ones), 1.0):          # compensated -> exactly 1.0
        print("sumprod_tenths")
    if math.isclose(math.sumprod([1e100, 1.0, -1e100], [1.0, 1.0, 1.0]), 1.0):
        print("sumprod_cancel")
    if math.isclose(1.0, 2.0, rel_tol=math.nan, abs_tol=10.0):  # NaN rel_tol must not hide abs_tol
        print("isclose_nan_reltol")

    # --- #1772: fsum special raises ---
    try:
        print(math.fsum([math.inf, -math.inf]))            # -inf + inf
    except ValueError:
        print("fsum_inf_minus_inf_ve")
    try:
        print(math.fsum([1e308, 1e308]))                   # intermediate overflow
    except ArithmeticError:
        print("fsum_overflow_ae")
