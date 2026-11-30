# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 6 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: scalar_abs_divmod ===
# Golden fixture: scalar abs / divmod (#1283).
#
# `abs` keeps integers exact (never via float): a signed int stays int64, an
# unsigned value is its own magnitude, and abs(INT64_MIN) — whose magnitude 2^63
# has no int64 result — raises a catchable ArithmeticError rather than wrapping.
# `divmod(a, b)` returns `(a // b, a % b)` using the same floored division and
# modulo as the operators, for every sign; a zero divisor raises
# ZeroDivisionError.

def c0_main():
    # abs of signed ints, exact.
    int64 a = -5
    print(abs(a))  # 5
    print(abs(3))  # 3
    int32 n = -1
    print(abs(n))  # 1
    int64 lo = -9223372036854775807
    print(abs(lo))  # 9223372036854775807

    # abs of floats (f64 magnitude).
    float64 f = -2.5
    print(abs(f))  # 2.5
    print(abs(-0.5))  # 0.5

    # abs of an unsigned value is identity.
    uint64 u = 7
    print(abs(u))  # 7

    # abs(INT64_MIN) overflows int64 -> catchable ArithmeticError.
    int64 mn = -9223372036854775807 - 1
    try:
        print(abs(mn))
    except ArithmeticError:
        print("abs-overflow")  # abs-overflow

    # divmod agrees with floored // and % for every sign combination.
    auto q, r = divmod(17, 5)
    print(q)  # 3
    print(r)  # 2
    auto q2, r2 = divmod(-17, 5)
    print(q2)  # -4
    print(r2)  # 3
    auto q3, r3 = divmod(17, -5)
    print(q3)  # -4
    print(r3)  # -3

    # divmod of floats.
    auto fq, fr = divmod(7.5, 2.0)
    print(fq)  # 3.0
    print(fr)  # 1.5

    # divmod of unsigned values.
    uint64 ua = 17
    uint64 ub = 5
    auto uq, ur = divmod(ua, ub)
    print(uq)  # 3
    print(ur)  # 2

    # divmod by zero -> catchable ZeroDivisionError.
    try:
        auto zq, zr = divmod(1, 0)
        print(zq)
    except ZeroDivisionError:
        print("divzero")  # divzero

# === case: scalar_float ===
# Golden fixture: the scalar `float` type (I#569), lowered as a 64-bit double.
# `float` is the Python-facing name for `f64`: it works as a binding, a function
# parameter and return, in arithmetic (`+ - * /`, true division — no integer
# flooring) and comparison, and an int value widens into it (D-0020). Values are
# chosen to format exactly (no platform-sensitive rounding).
def half(float x) -> float:
    return x / 2.0

def c1_main():
    float a = 1.5
    float b = 0.5
    print(a + b)  # 2.0
    print(a - b)  # 1.0
    print(a * b)  # 0.75
    print(a / b)  # 3.0  (true division)
    print(a > b)  # True
    print(a == 1.5)  # True
    print(a < b)  # False
    print(half(3.0))  # 1.5
    float c = 3  # an int literal widens into a float
    print(c)  # 3.0
    print(c + 1)  # 4.0  (mixed int/float arithmetic is float)

# === case: scalar_int ===
# Golden fixture: the scalar `int` type (I#581), the Python-facing name for the
# 64-bit signed integer (`int64`/`i64`). It works as a binding, a function
# parameter and return, in arithmetic and comparison, and as a `list[int]`
# element — which reuses the existing i64 collection word, so no new runtime.
def add(int a, int b) -> int:
    return a + b

def c2_main():
    list[int] xs = [1, 2, 3]
    print(len(xs))  # 3
    int total = 0
    for x in xs:
        total = total + x
    print(total)  # 6
    print(add(4, 5))  # 9
    int a = 7
    print(a // 2)  # 3  (floor division stays integer)
    print(a > 3)  # True
    print(a == 7)  # True

# === case: scalar_minmax ===
# Golden fixture: exact scalar min/max (#1279).
#
# Proves integer `min`/`max` select the lesser / greater WITHOUT routing through
# float: adjacent int64 values above 2^53 — where the f64 mantissa can no longer
# distinguish neighbours — stay distinct. Also covers equal inputs, negatives,
# mixed int widths, the full int64 range, unsigned values above INT64_MAX, and
# the float path. Mirrors the DNS deadline use case (zaplang-io/dns#6).

def earlier(int64 attempt_ns, int64 lifetime_ns) -> int64:
    return min(attempt_ns, lifetime_ns)

def c3_main():
    # Adjacent int64 neighbours above 2^53: as f64 both round to the same
    # double, so a float path would collapse them. The integer path is exact.
    print(earlier(9007199254740993, 9007199254740992))  # 9007199254740992
    print(earlier(9007199254740993, 9007199254740994))  # 9007199254740993
    print(max(9007199254740993, 9007199254740992))  # 9007199254740993
    print(max(9007199254740993, 9007199254740994))  # 9007199254740994

    # Equal inputs return that value.
    print(min(42, 42))  # 42
    print(max(42, 42))  # 42

    # Negative operands (signed comparison).
    print(min(-5, -9))  # -9
    print(max(-5, -9))  # -5
    print(min(-1, 1))  # -1
    print(max(-1, 1))  # 1

    # Mixed int widths join to int64.
    int32 a = 7
    int64 b = 3
    print(min(a, b))  # 3
    print(max(a, b))  # 7

    # Near-full int64 range: a large negative vs INT64_MAX.
    int64 lo = -9223372036854775807
    int64 hi = 9223372036854775807
    print(min(lo, hi))  # -9223372036854775807
    print(max(lo, hi))  # 9223372036854775807

    # Unsigned values above INT64_MAX compare as unsigned, not as negative:
    # `uint64(0) - uint64(1)` wraps to the maximum uint64 (#552), which a signed
    # compare would read as -1.
    uint64 umax = uint64(0) - uint64(1)
    uint64 u2 = 1
    print(min(umax, u2))  # 1
    print(max(umax, u2))  # 18446744073709551615

    # Float path: ordered compare at f64.
    print(min(1.5, 2.5))  # 1.5
    print(max(1.5, 2.5))  # 2.5
    print(min(-2.5, -1.5))  # -2.5

# === case: scalar_minmax_variadic ===
# Golden fixture: variadic min/max and exact sum (#1284).
#
# `min`/`max` take two or more scalar arguments and fold a compare + select,
# keeping integers exact. `sum(list)` reduces at the element type, so summing
# int64 values stays exact (never routed through float).

def c4_main():
    # Variadic integer min/max (folded left to right).
    print(min(5, 2, 8, 1))  # 1
    print(max(5, 2, 8, 1))  # 8
    print(min(3, 3, 3))  # 3
    print(max(-5, -2, -9))  # -2
    print(min(-5, -2, -9))  # -9

    # Variadic float min/max.
    print(min(1.5, 2.5, 0.5))  # 0.5
    print(max(1.5, 2.5, 0.5))  # 2.5

    # Exact sum over an int64 list (binds into an int slot).
    int64 s = sum([10, 20, 30, 40])
    print(s)  # 100

    # Sum over a float list.
    float64 fs = sum([1.5, 2.5, 1.0])
    print(fs)  # 5.0

    # Exact: summing values above 2^53 stays exact — a float accumulator would
    # round 9007199254740992 + 1 back to 9007199254740992.
    int64 big = sum([9007199254740992, 1, 1])
    print(big)  # 9007199254740994

# === case: scalar_round_pow ===
# Golden fixture: Python built-in round() / pow() (#1381).
#
# round() uses banker's rounding (ties-to-even), distinct from math.round
# (half-away-from-zero): round(float) -> int64, round(float, n) -> float64,
# round(int[, n]) -> int (power-of-ten rounding for n<0). An out-of-range
# round raises a catchable ArithmeticError.
#
# pow(b, e) is exactly `b ** e` over the numeric tower; pow(b, e, mod) is
# integer modular exponentiation whose result takes the sign of the modulus.
# A zero modulus or a negative exponent in the 3-arg form raises ValueError;
# a negative integer exponent in the 2-arg form raises ValueError (int ** int
# stays int).

def c5_main():
    # round(float) -> int64, ties-to-even.
    print(round(2.5))  # 2
    print(round(3.5))  # 4
    print(round(0.5))  # 0
    print(round(1.5))  # 2
    print(round(2.4))  # 2
    print(round(2.6))  # 3
    print(round(-2.5))  # -2

    # round(float, ndigits) -> float64.
    print(round(3.14159, 2))  # 3.14
    print(round(3.14159, 4))  # 3.1416
    print(round(2.675, 2))  # 2.68  (binary caveat: 2.675*100 == 267.5 in f64; CPython's dtoa gives 2.67 — see ADR)
    print(round(1.005, 2))  # 1.0  (binary caveat; here it agrees with CPython)
    print(round(2.5, 0))  # 2.0
    print(round(12345.0, -2))  # 12300.0

    # round(int) is identity; round(int, n<0) rounds to a power of ten (even).
    print(round(7))  # 7
    print(round(-7))  # -7
    print(round(12345, -2))  # 12300
    print(round(12350, -2))  # 12400   (quotient 123 odd -> up to even)
    print(round(12450, -2))  # 12400   (quotient 124 even -> stays)
    print(round(-12350, -2))  # -12400
    print(round(50, -2))  # 0   (tie -> even 0)
    print(round(150, -2))  # 200   (tie, quotient 1 odd -> 2)

    # round overflow -> catchable ArithmeticError.
    try:
        print(round(1.0e19))
    except ArithmeticError:
        print("round-overflow")  # round-overflow

    # pow(b, e) == b ** e: int-exact and float via the numeric tower.
    print(pow(2, 10))  # 1024
    print(pow(5, 3))  # 125
    print(pow(2, 0))  # 1
    print(pow(2, 62))  # 4611686018427387904
    print(pow(2.0, 10.0))  # 1024.0

    # pow(b, e, mod): integer modular exponentiation (sign of the modulus).
    print(pow(2, 10, 1000))  # 24
    print(pow(3, 4, 5))  # 1
    print(pow(10, 9, 7))  # 6
    print(pow(2, 0, 1))  # 0
    print(pow(-2, 3, 7))  # 6
    print(pow(2, 3, -7))  # -6

    # 3-arg pow faults -> ValueError.
    try:
        print(pow(5, 3, 0))
    except ValueError:
        print("pow-mod-zero")  # pow-mod-zero
    try:
        print(pow(2, -1, 5))
    except ValueError:
        print("pow-neg-exp")  # pow-neg-exp

    # 2-arg pow with a negative integer exponent raises (int ** stays int).
    try:
        print(pow(2, -1))
    except ValueError:
        print("pow-neg")  # pow-neg

def main():
    print("== case: scalar_abs_divmod ==")
    c0_main()
    print("== case: scalar_float ==")
    c1_main()
    print("== case: scalar_int ==")
    c2_main()
    print("== case: scalar_minmax ==")
    c3_main()
    print("== case: scalar_minmax_variadic ==")
    c4_main()
    print("== case: scalar_round_pow ==")
    c5_main()
