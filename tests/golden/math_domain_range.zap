# Golden fixture: math domain / range errors now raise (#1773, amends D-0234).
# A domain violation raises a catchable ValueError; a range overflow raises a
# catchable ArithmeticError; a quiet NaN argument propagates (no raise). Each
# case prints a fixed label so the expected output is independent of float
# formatting. Mirrors CPython, where these raise ValueError / OverflowError.
import math


def main():
    # --- domain errors -> ValueError ---
    try:
        print(math.sqrt(-1.0))
    except ValueError:
        print("sqrt_ve")
    try:
        print(math.log(0.0))
    except ValueError:
        print("log0_ve")
    try:
        print(math.log(-1.0))
    except ValueError:
        print("logneg_ve")
    try:
        print(math.log2(0.0))
    except ValueError:
        print("log2_ve")
    try:
        print(math.log10(-1.0))
    except ValueError:
        print("log10_ve")
    try:
        print(math.log1p(-1.0))
    except ValueError:
        print("log1p_ve")
    try:
        print(math.asin(2.0))
    except ValueError:
        print("asin_ve")
    try:
        print(math.acos(2.0))
    except ValueError:
        print("acos_ve")
    try:
        print(math.acosh(0.5))
    except ValueError:
        print("acosh_ve")
    try:
        print(math.atanh(1.0))
    except ValueError:
        print("atanh_ve")
    try:
        print(math.sin(math.inf))
    except ValueError:
        print("sininf_ve")
    try:
        print(math.cos(math.inf))
    except ValueError:
        print("cosinf_ve")
    try:
        print(math.tan(math.inf))
    except ValueError:
        print("taninf_ve")
    try:
        print(math.fmod(1.0, 0.0))
    except ValueError:
        print("fmod0_ve")
    try:
        print(math.fmod(math.inf, 1.0))
    except ValueError:
        print("fmodinf_ve")
    try:
        print(math.remainder(1.0, 0.0))
    except ValueError:
        print("rem0_ve")
    try:
        print(math.pow(0.0, -1.0))
    except ValueError:
        print("pow_pole_ve")
    try:
        print(math.pow(-8.0, 1.0 / 3.0))
    except ValueError:
        print("pow_negbase_ve")
    try:
        print(math.gamma(0.0))
    except ValueError:
        print("gamma0_ve")
    try:
        print(math.gamma(-1.0))
    except ValueError:
        print("gammaneg_ve")
    try:
        print(math.lgamma(0.0))
    except ValueError:
        print("lgamma0_ve")
    try:
        print(math.fma(math.inf, 0.0, 1.0))
    except ValueError:
        print("fma_invalid_ve")

    # --- range errors -> ArithmeticError ---
    try:
        print(math.exp(1000.0))
    except ArithmeticError:
        print("exp_ae")
    try:
        print(math.exp2(2000.0))
    except ArithmeticError:
        print("exp2_ae")
    try:
        print(math.expm1(1000.0))
    except ArithmeticError:
        print("expm1_ae")
    try:
        print(math.cosh(1000.0))
    except ArithmeticError:
        print("cosh_ae")
    try:
        print(math.sinh(1000.0))
    except ArithmeticError:
        print("sinh_ae")
    try:
        print(math.pow(10.0, 400.0))
    except ArithmeticError:
        print("pow_overflow_ae")
    try:
        print(math.ldexp(1.0, 2000))
    except ArithmeticError:
        print("ldexp_ae")
    try:
        print(math.gamma(172.0))
    except ArithmeticError:
        print("gamma_overflow_ae")
    try:
        print(math.lgamma(1e308))
    except ArithmeticError:
        print("lgamma_overflow_ae")
    try:
        print(math.fma(1e308, 10.0, 0.0))
    except ArithmeticError:
        print("fma_overflow_ae")

    # --- a quiet NaN argument propagates (no raise), as in CPython ---
    if math.isnan(math.sqrt(math.nan)):
        print("sqrt_nan_prop")
    if math.isnan(math.sin(math.nan)):
        print("sin_nan_prop")
    if math.isnan(math.log(math.nan)):
        print("log_nan_prop")

    # --- valid inputs still return their value (no spurious raise) ---
    if math.isclose(math.sqrt(4.0), 2.0):
        print("sqrt_ok")
    if math.isclose(math.pow(2.0, 10.0), 1024.0):
        print("pow_ok")
    if math.isclose(math.gamma(5.0), 24.0):
        print("gamma_ok")
