# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 24 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import decimal
import fractions
import json
import datetime
import time
import fs
import os
import io
import math
import statistics

# === case: bigint_division ===
# Golden (#1084): native bigint floor-division and modulo via the word-wise
# long-division kernel (Knuth Algorithm D + single-limb fast path). Pins
# exactness across operand sizes, the Algorithm-D add-back correction, all
# four sign combinations with the floor/modulo identity, limb-boundary and
# mid-limb powers of two, and catchable divide-by-zero. Expected values are
# Python-computed goldens.
def c0_main():
    print("ss_q=" + str(bigint(987654321) // bigint(12345)))
    print("ss_r=" + str(bigint(987654321) % bigint(12345)))
    print("ms_q=" + str(123456789012345678901234567890123456789 // bigint(1000000007)))
    print("ms_r=" + str(123456789012345678901234567890123456789 % bigint(1000000007)))
    print(
        "near_q=" + str(1287149561274489321559106399827761228238019118776869764261461898597289346887060509772979932624022729058243058385902660881960372749946870714857630304584073586 // 429049853758163107186368799942587076079339706258956588087153966199096448962353503257659977541340909686081019461967553627320124249982290238285876768194691195),
    )
    print(
        "near_r=" + str(1287149561274489321559106399827761228238019118776869764261461898597289346887060509772979932624022729058243058385902660881960372749946870714857630304584073586 % 429049853758163107186368799942587076079339706258956588087153966199096448962353503257659977541340909686081019461967553627320124249982290238285876768194691195),
    )
    print(
        "big_q=" + str(2582249878086908589655919172003011874329705792829223512830659356540647622016841194629645353280137831435903171972747493375 // 1180591620717411303431),
    )
    print(
        "big_r=" + str(2582249878086908589655919172003011874329705792829223512830659356540647622016841194629645353280137831435903171972747493375 % 1180591620717411303431),
    )
    print(
        "longdiv_q=" + str(bigint(5) // 1606938044258990275541962092341162602522202993782792835301475),
    )
    print(
        "longdiv_r=" + str(bigint(5) % 1606938044258990275541962092341162602522202993782792835301475),
    )
    print(
        "addback_q=" + str(33607470512262903703135561781567130895 // 52507287660550035351322038002),
    )
    print(
        "addback_r=" + str(33607470512262903703135561781567130895 % 52507287660550035351322038002),
    )
    print(
        "sgn_pp_q=" + str(98765432109876543210987654321098765432 // 123456789012345678901),
    )
    print(
        "sgn_pp_r=" + str(98765432109876543210987654321098765432 % 123456789012345678901),
    )
    print(
        "sgn_pp_id=" + str(98765432109876543210987654321098765432 // 123456789012345678901 * 123456789012345678901 + 98765432109876543210987654321098765432 % 123456789012345678901 - 98765432109876543210987654321098765432),
    )
    print(
        "sgn_pn_q=" + str(98765432109876543210987654321098765432 // (bigint(0) - 123456789012345678901)),
    )
    print(
        "sgn_pn_r=" + str(98765432109876543210987654321098765432 % (bigint(0) - 123456789012345678901)),
    )
    print(
        "sgn_pn_id=" + str(98765432109876543210987654321098765432 // (bigint(0) - 123456789012345678901) * (bigint(0) - 123456789012345678901) + 98765432109876543210987654321098765432 % (bigint(0) - 123456789012345678901) - 98765432109876543210987654321098765432),
    )
    print(
        "sgn_np_q=" + str((bigint(0) - 98765432109876543210987654321098765432) // 123456789012345678901),
    )
    print(
        "sgn_np_r=" + str((bigint(0) - 98765432109876543210987654321098765432) % 123456789012345678901),
    )
    print(
        "sgn_np_id=" + str((bigint(0) - 98765432109876543210987654321098765432) // 123456789012345678901 * 123456789012345678901 + (bigint(0) - 98765432109876543210987654321098765432) % 123456789012345678901 - (bigint(0) - 98765432109876543210987654321098765432)),
    )
    print(
        "sgn_nn_q=" + str((bigint(0) - 98765432109876543210987654321098765432) // (bigint(0) - 123456789012345678901)),
    )
    print(
        "sgn_nn_r=" + str((bigint(0) - 98765432109876543210987654321098765432) % (bigint(0) - 123456789012345678901)),
    )
    print(
        "sgn_nn_id=" + str((bigint(0) - 98765432109876543210987654321098765432) // (bigint(0) - 123456789012345678901) * (bigint(0) - 123456789012345678901) + (bigint(0) - 98765432109876543210987654321098765432) % (bigint(0) - 123456789012345678901) - (bigint(0) - 98765432109876543210987654321098765432)),
    )
    print(
        "by1_q=" + str(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905 // 1),
    )
    print(
        "by1_r=" + str(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905 % 1),
    )
    print(
        "bym1_q=" + str(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905 // (0 - 1)),
    )
    print(
        "bym1_r=" + str(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905 % (0 - 1)),
    )
    print(
        "zero_q=" + str(0 // 2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905),
    )
    print(
        "zero_r=" + str(0 % 2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905),
    )
    print(
        "eq_q=" + str(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905 // 2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905),
    )
    print(
        "eq_r=" + str(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905 % 2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905),
    )
    print(
        "eqneg_q=" + str(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905 // (bigint(0) - 2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905)),
    )
    print(
        "eqneg_r=" + str(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905 % (bigint(0) - 2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905)),
    )
    print(
        "p2_limb_q=" + str(340282366920938463463374607431768211456 // 18446744073709551616),
    )
    print(
        "p2_limb_r=" + str(340282366920938463463374607431768211456 % 18446744073709551616),
    )
    print("p2_mid_q=" + str(1361129467683753853853498429727072845829 // 8589934592))
    print("p2_mid_r=" + str(1361129467683753853853498429727072845829 % 8589934592))
    print(
        "p2_off_q=" + str(1606938044258990275541962092341162602522202993782792835301376 // 18446744073709551617),
    )
    print(
        "p2_off_r=" + str(1606938044258990275541962092341162602522202993782792835301376 % 18446744073709551617),
    )
    auto den = bigint(
        429049853758163107186368799942587076079339706258956588087153966199096448962353503257659977541340909686081019461967553627320124249982290238285876768194691195,
    )
    auto num = 3 * den + 1
    auto acc = bigint(0)
    for i in range(1000):
        acc = acc + num // den
    print("loop_sum=" + str(acc))
    auto z = bigint(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905) - bigint(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905)
    try:
        auto bad = bigint(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905) // z
        print("divzero_q=NORAISE")
    except ZeroDivisionError:
        print("divzero_q=caught")
    try:
        auto bad2 = bigint(2037035976334486086268445688409378161051468393665936250636142984655581756222139699589808905) % z
        print("divzero_r=NORAISE")
    except ZeroDivisionError:
        print("divzero_r=caught")

    print(
        "bigint powers",
        bigint(10) ** bigint(1),
        bigint(-3) ** bigint(5),
        bigint(2) ** bigint(100),
    )
    print(
        "bigint special powers",
        bigint(0) ** bigint(0),
        bigint(-1) ** 18446744073709551617,
    )
    print(
        "bigint parse zero",
        bigint("0"),
        bigint("-0"),
        bigint("+0x0"),
        bigint("0b0_0"),
    )
    for s in ["", "+", "-", "___", "0x", "-0x_", "+0o", "0b", "0b2"]:
        try:
            print(bigint(s))
        except ValueError:
            print("caught bigint input", repr(s))

# === case: bitfield_pack ===
# Golden fixture: C-style bitfields on a value struct (I#173, D-0068).
#
# `Pack` declares four bitfields that pack into one 16-bit backing word:
#   int64 a : 4   (signed 4-bit, -8..7)   bits 0..3
#   int64 b : 4   (signed 4-bit, -8..7)   bits 4..7
#   Color  c : 2  (enum, 0..3)            bits 8..9
#   bool   d : 1                          bit  10        (11 bits total -> u16)
#
# The program proves: each field round-trips (including the signed max 7 and
# min -8, the enum's top value, and a true bool); writing one field leaves its
# neighbours untouched (adjacent-field independence, no corruption); and the
# packed value struct works through a method, inside a `list`, and as a generic
# type argument. Deterministic stdout, green under both collectors.

enum Color:
    RED  # 0
    GREEN  # 1
    BLUE  # 2
    WHITE  # 3  -> needs 2 bits

value struct Pack:
    int64 a: 4
    int64 b: 4
    Color c: 2
    bool d: 1

    # A method on a packed value struct: reads two bitfields and adds them.
    def ab_sum(self) -> int64:
        return self.a + self.b

# bool -> 0/1 so stdout is deterministic.
def b2i(bool x) -> int64:
    if x:
        return 1
    return 0

# Generic identity: exercises the packed value struct as a generic type arg.
def echo[T](T x) -> T:
    return x

def c1_main():
    # Set each field to a boundary value and read it back.
    auto p = Pack(a=7, b=-8, c=Color.WHITE, d=True)
    print(p.a)  # 7   (signed 4-bit max)
    print(p.b)  # -8  (signed 4-bit min, sign-extended on read)
    print(b2i(p.c == Color.WHITE))  # 1 (enum top value round-trips)
    print(b2i(p.d))  # 1
    print(p.ab_sum())  # -1  (7 + -8, via a method)

    # Adjacent-field independence: mutate only `b`; a, c, d must be unchanged.
    p.b = 5
    print(p.a)  # 7   — untouched
    print(p.b)  # 5
    print(b2i(p.c == Color.WHITE))  # 1 — untouched
    print(b2i(p.d))  # 1   — untouched

    # Flip `d` off; neighbours still intact.
    p.d = False
    print(b2i(p.d))  # 0
    print(p.a)  # 7
    print(p.b)  # 5

    # Value semantics (D-0051): a copy's mutation does not escape.
    auto q = p
    q.a = -1
    print(p.a)  # 7   — original unchanged
    print(q.a)  # -1

    # Inside a collection (boxed copy) — fields read back correctly.
    auto xs = [Pack(a=1, b=2, c=Color.GREEN, d=True)]
    print(xs[0].a)  # 1
    print(xs[0].b)  # 2
    print(b2i(xs[0].c == Color.GREEN))  # 1

    # As a generic type argument.
    auto r = echo(Pack(a=3, b=-4, c=Color.BLUE, d=False))
    print(r.a)  # 3
    print(r.b)  # -4
    print(b2i(r.c == Color.BLUE))  # 1
    print(b2i(r.d))  # 0

# === case: decimal_module ===
# Golden fixture: the `decimal` module (#981, #981, epic #966) — the exact
# base-10 `Decimal` type (money / billing correctness). Software arbitrary-
# precision decimal over the prelude `bigint` (coefficient + exponent), so it is
# pure prelude Zap with no runtime C. The headline guarantee is exactness:
# `Decimal("0.1") + Decimal("0.2") == Decimal("0.3")` (binary float cannot).
#
# `+ - *` are exact (scale preserved); `/` rounds to a per-call precision with a
# selectable rounding mode (string tags, full GDAS set, default half-even);
# `quantize` sets the scale with rounding. Construction is from str / int only —
# a float argument is a compile error; `decimal.from_float` is the explicit
# opt-in. Every expected value here is cross-checked against CPython's `decimal`.
#
# Documented divergences exercised: no signed zero (a zero result is unsigned),
# no Inf/NaN, Python's `InvalidOperation`/`DivisionByZero` map to `ValueError`.

def c2_main():
    # --- the exactness guarantee (the whole reason the type exists) ---
    auto a = decimal.Decimal("0.1")
    auto b = decimal.Decimal("0.2")
    print("exact_sum", str(a + b), str(a + b == decimal.Decimal("0.3")))

    # --- construction + str round-trip (fixed-point and scientific forms) ---
    print("parse_fixed", str(decimal.Decimal("1.50")), str(decimal.Decimal("-0.001")))
    print("parse_int", str(decimal.Decimal(42)), str(decimal.Decimal(-7)))
    print("parse_leadzero", str(decimal.Decimal("000123")), str(decimal.Decimal(".5")))
    print("parse_dot", str(decimal.Decimal("1.")), str(decimal.Decimal("+42")))
    print("parse_ws", str(decimal.Decimal("  3.14  ")))
    print("parse_sci", str(decimal.Decimal("1.5e3")), str(decimal.Decimal("1E-2")))
    print("parse_bigexp", str(decimal.Decimal("9.99E+5")), str(decimal.Decimal("1e10")))
    print("zero_scale", str(decimal.Decimal("0.00")), str(decimal.Decimal("0")))

    # --- big coefficients (arbitrary precision via bigint) ---
    auto big = decimal.Decimal("123456789012345678901234567890.12345")
    print("big_sum", str(big + decimal.Decimal("0.00005")))
    print(
        "big_mul",
        str(
            decimal.Decimal("99999999999999999999") * decimal.Decimal("99999999999999999999"),
        ),
    )

    # --- arithmetic exactness + scale preservation ---
    print("add_scale", str(decimal.Decimal("1.5") + decimal.Decimal("2.25")))
    print("sub", str(decimal.Decimal("5.00") - decimal.Decimal("1.1")))
    print("sub_neg", str(decimal.Decimal("1") - decimal.Decimal("3")))
    print("mul_scale", str(decimal.Decimal("1.50") * decimal.Decimal("1.50")))
    print("mul_zero", str(decimal.Decimal("0") * decimal.Decimal("-3.75")))

    # --- division: exact results reduce to the ideal exponent (like CPython) ---
    auto one = decimal.Decimal(1)
    print("div_exact", str(one / decimal.Decimal(2)), str(one / decimal.Decimal(4)))
    print("div_ten", str(one / decimal.Decimal(10)))
    # --- division: non-terminating, rounded to the requested precision ---
    print("div_third_28", str(one / decimal.Decimal(3)))
    print("div_third_5", str(one.div(decimal.Decimal(3), 5)))
    print("div_seventh_10", str(one.div(decimal.Decimal(7), 10)))
    print("div_neg", str(decimal.Decimal(-5) / decimal.Decimal(3)))
    print(
        "div_rounding",
        str(decimal.Decimal(2).div(decimal.Decimal(3), 1, "ROUND_UP")),
    )

    # --- all eight rounding modes, on a classic half-way tie (quantize to int) ---
    auto tie = decimal.Decimal("2.5")
    auto q1 = decimal.Decimal("1")
    print(
        "round_half_even",
        str(tie.quantize(q1, "ROUND_HALF_EVEN")),
        str(decimal.Decimal("3.5").quantize(q1, "ROUND_HALF_EVEN")),
    )
    print("round_half_up", str(tie.quantize(q1, "ROUND_HALF_UP")))
    print("round_half_down", str(tie.quantize(q1, "ROUND_HALF_DOWN")))
    print("round_down", str(tie.quantize(q1, "ROUND_DOWN")))
    print("round_up", str(tie.quantize(q1, "ROUND_UP")))
    print(
        "round_floor",
        str(decimal.Decimal("-2.5").quantize(q1, "ROUND_FLOOR")),
        str(tie.quantize(q1, "ROUND_FLOOR")),
    )
    print(
        "round_ceiling",
        str(decimal.Decimal("-2.5").quantize(q1, "ROUND_CEILING")),
        str(tie.quantize(q1, "ROUND_CEILING")),
    )
    print(
        "round_05up",
        str(decimal.Decimal("1.5").quantize(q1, "ROUND_05UP")),
        str(decimal.Decimal("2.5").quantize(q1, "ROUND_05UP")),
    )

    # --- quantize to cents (the money operation) + scale up (append zeros) ---
    print("cents_even", str(decimal.Decimal("1.005").quantize(decimal.Decimal("0.01"))))
    print(
        "cents_default",
        str(decimal.Decimal("19.995").quantize(decimal.Decimal("0.01"))),
    )
    print(
        "cents_neg",
        str(
            decimal.Decimal("-1.005").quantize(
                decimal.Decimal("0.01"),
                "ROUND_HALF_UP",
            ),
        ),
    )
    print("scale_up", str(decimal.Decimal("1.5").quantize(decimal.Decimal("0.0001"))))
    print("to_integral", str(decimal.Decimal("2.675").to_integral_value()))

    # --- comparisons (value equality ignores scale: 1.0 == 1.00) ---
    print("eq_scale", str(decimal.Decimal("1.0") == decimal.Decimal("1.00")))
    print(
        "cmp",
        str(decimal.Decimal("0.1") < decimal.Decimal("0.10000001")),
        str(decimal.Decimal("2.5") >= decimal.Decimal("2.5")),
    )
    print("ne", str(decimal.Decimal("1.0") != decimal.Decimal("1.01")))
    print(
        "cmp_neg",
        str(decimal.Decimal("-1") < decimal.Decimal("0")),
        str(decimal.Decimal("-0.5") > decimal.Decimal("-0.6")),
    )

    # --- conversions ---
    print(
        "to_int_trunc",
        str(decimal.Decimal("1.9").to_int()),
        str(decimal.Decimal("-1.9").to_int()),
    )
    print("to_int_big", str(decimal.Decimal("999.999").to_int()))
    print(
        "exponent",
        str(decimal.Decimal("1.500").exponent()),
        str(decimal.Decimal("150").exponent()),
    )
    print(
        "is_zero",
        str(decimal.Decimal("0.00").is_zero()),
        str(decimal.Decimal("0.01").is_zero()),
    )

    # --- explicit float opt-in (shortest round-trip, not exact-binary) ---
    print("from_float", str(decimal.from_float(1.25)), str(decimal.from_float(0.5)))

    # --- the summed-line-items use case: list[Decimal] totals exactly ---
    list[Decimal] cart = [
        decimal.Decimal("9.99"),
        decimal.Decimal("0.01"),
        decimal.Decimal("5.00"),
    ]
    Decimal total = decimal.Decimal("0.00")
    for item in cart:
        total = total + item
    print("cart_total", str(total))

    # --- exception paths (flat model: all map to ValueError) ---
    try:
        auto bad = decimal.Decimal("1.2.3")
        print("unreached")
    except ValueError:
        print("caught_parse")
    try:
        auto dz = decimal.Decimal(1) / decimal.Decimal(0)
        print("unreached")
    except ZeroDivisionError:
        print("caught_divzero")
    try:
        auto bm = decimal.Decimal("1").quantize(decimal.Decimal("0.1"), "ROUND_BOGUS")
        print("unreached")
    except ValueError:
        print("caught_badmode")

    print(
        "decimal inputs",
        decimal.Decimal(),
        decimal.Decimal(value=decimal.Decimal("1.50")),
        decimal.Decimal(1000000000000000000000000000000),
        decimal.Decimal(uint64(0) - uint64(1)),
        decimal.from_float(bigint("9007199254740993")),
        Decimal.from_float(f=1.25),
    )
    print(
        "decimal text inputs",
        decimal.Decimal("\t 1_000.5\n"),
        decimal.Decimal("\u00a0+_12e_+0_1\u3000"),
    )
    for literal in ["", " _ ", "1 2", "1e+", "١٢", "Infinity42"]:
        try:
            print(decimal.Decimal(literal))
        except ValueError:
            print("caught decimal input")

    # #1852: zero truthiness and preferred exponents are independent of scale.
    auto zero = decimal.Decimal("0.000")
    auto nonzero = decimal.Decimal("-0.01")
    if zero:
        print("unreached")
    while nonzero:
        print("decimal truth", not zero, not nonzero)
        nonzero = zero
    print("decimal and/or", zero and True, zero or True, decimal.Decimal("-1") and True)
    print(
        "zero quotient",
        str(zero / decimal.Decimal("-2.0")),
        str(decimal.Decimal("0E+3") / decimal.Decimal(7)),
        str(decimal.Decimal(0) / decimal.Decimal("0.001")),
        str(decimal.Decimal("0E-4").div(decimal.Decimal(2), prec=1)),
    )
    auto written_negative_zero = decimal.Decimal("-0E+3")
    auto divided_negative_zero = decimal.Decimal("-0.00") / decimal.Decimal(2)
    print(
        "decimal signed zero",
        str(written_negative_zero),
        str(divided_negative_zero),
        written_negative_zero.is_signed(),
        divided_negative_zero.is_signed(),
    )
    print(
        "integral exponent",
        str(decimal.Decimal("1E+3").to_integral_value()),
        str(decimal.Decimal("-12E+1").to_integral_value()),
        str(decimal.Decimal("0E+2").to_integral_value()),
        str(zero.to_integral_value()),
    )
    for mode in ["ROUND_HALF_EVEN", "ROUND_HALF_UP", "ROUND_HALF_DOWN", "ROUND_DOWN", "ROUND_UP", "ROUND_FLOOR", "ROUND_CEILING", "ROUND_05UP"]:
        print(
            mode,
            str(decimal.Decimal("2.5").to_integral_value(rounding=mode)),
            str(decimal.Decimal("-2.5").to_integral_value(rounding=mode)),
        )
    try:
        print(decimal.Decimal("1E+3").to_integral_value(rounding="invalid"))
    except ValueError:
        print("caught integral rounding")

    # #1853: comparable exponents can be far larger than an alignment shift.
    auto huge = decimal.Decimal("1e1000000000")
    auto tiny = decimal.Decimal("1e-1000000000")
    print("extreme exponents", huge.exponent(), tiny.exponent())
    print(
        "extreme compare",
        huge > decimal.Decimal(1),
        tiny > zero,
        -huge < decimal.Decimal(-1),
        decimal.Decimal("1.000e1000000000") == huge,
        tiny < decimal.Decimal("101e-1000000000"),
        decimal.Decimal("0e1000000000") == zero,
    )
    print(
        "extreme truncation",
        tiny.to_int(),
        tiny.to_integral_value(rounding="ROUND_UP"),
    )
    for s in ["1e18446744073709551616", "1e18446744073709551618", "1e9223372036854775808", "1e1000000001", "1e-1000000001", "1.0e-1000000000"]:
        try:
            print(decimal.Decimal(s))
        except ValueError:
            print("caught exponent range", s)
    for prec in [0, -1, -5, 10001, 9223372036854775807]:
        try:
            print(decimal.Decimal(1).div(decimal.Decimal(3), prec=prec))
        except ValueError:
            print("caught precision range", prec)
    print(
        "division precision boundary",
        len(str(decimal.Decimal(1).div(decimal.Decimal(19), prec=10000))),
    )
    print(
        "alignment boundary",
        len(str(decimal.Decimal("1e10000") + decimal.Decimal(1))),
    )
    try:
        print(decimal.Decimal("1e10001") + decimal.Decimal(1))
    except ValueError:
        print("caught alignment range")
    try:
        print(huge * decimal.Decimal("1e1"))
    except ValueError:
        print("caught result exponent")

    # #1854: Decimal quotient truncates and its remainder follows the dividend.
    for left in ["7.00", "-7.00", "5", "-5", "0.00"]:
        for right in ["2.0", "-2.0"]:
            auto x = decimal.Decimal(left)
            auto y = decimal.Decimal(right)
            auto pair = divmod(x, y)
            print(
                "decimal quotients",
                x // y,
                x % y,
                pair[0],
                pair[1],
                x.remainder_near(y),
            )
    auto changed = decimal.Decimal("-7.00")
    changed //= decimal.Decimal(2)
    changed %= decimal.Decimal("-2.0")
    changed **= decimal.Decimal(2)
    print(
        "decimal unary and augmented",
        +decimal.Decimal("-2.50"),
        abs(decimal.Decimal("-2.50")),
        changed,
    )
    print(
        "decimal powers",
        decimal.Decimal(2) ** decimal.Decimal(10),
        decimal.Decimal("-1.50") ** decimal.Decimal(3),
        decimal.Decimal(2) ** decimal.Decimal(-3),
        decimal.Decimal("2.5") ** decimal.Decimal("0.5"),
        decimal.Decimal("32") ** decimal.Decimal("-0.2"),
        decimal.Decimal("0.04") ** decimal.Decimal("0.5"),
    )
    print(
        "decimal zero powers",
        decimal.Decimal("0.00") ** decimal.Decimal(2),
        decimal.Decimal("0E+5") ** decimal.Decimal("0.5"),
    )
    print("decimal zero negative power", decimal.Decimal(0) ** decimal.Decimal(-1))
    for op in ["//", "%", "divmod", "near", "zero power", "fractional power"]:
        try:
            auto one = decimal.Decimal(1)
            auto z = decimal.Decimal(0)
            if op == "//":
                print(one // z)
            elif op == "%":
                print(one % z)
            elif op == "divmod":
                print(divmod(one, z))
            elif op == "near":
                print(one.remainder_near(z))
            elif op == "zero power":
                print(z ** z)
            else:
                print((-one) ** decimal.Decimal("0.5"))
        except ZeroDivisionError:
            print("caught decimal zero divisor", op)
        except ValueError:
            print("caught decimal operator", op)

    auto named_rounding = [
        decimal.ROUND_HALF_EVEN,
        decimal.ROUND_HALF_UP,
        decimal.ROUND_HALF_DOWN,
        decimal.ROUND_DOWN,
        decimal.ROUND_UP,
        decimal.ROUND_FLOOR,
        decimal.ROUND_CEILING,
        decimal.ROUND_05UP,
    ]
    print("decimal rounding constants", named_rounding)
    print(
        "decimal named rounding",
        decimal.Decimal("2.5").quantize(
            exp=decimal.Decimal(1),
            rounding=decimal.ROUND_HALF_UP,
        ),
    )
    try:
        print(decimal.Decimal(1).div(decimal.Decimal("0.00")))
    except ArithmeticError:
        print("caught decimal division as arithmetic error")

    # The reduced denominator is 256 at the limit and 320 for 0.003125.
    auto power_base = decimal.Decimal(27)
    print("fractional power at limit", power_base ** decimal.Decimal("0.00390625"))
    for exponent in ["0.003125", "0.3333333333"]:
        try:
            print(power_base ** decimal.Decimal(exponent))
        except ValueError:
            print("caught fractional power limit", exponent)

    # #1855: exact promotion in both operand orders, also for narrow and unsigned values.
    auto amount = decimal.Decimal("2.00")
    int8 narrow = -3
    uint16 unsigned = 3
    uint64 max_word = uint64(0) - uint64(1)
    bigint large = bigint("1000000000000000000000000000000")
    print(
        "decimal mixed add",
        amount + narrow,
        narrow + amount,
        amount + max_word,
        large + amount,
    )
    print("decimal mixed subtract", amount - unsigned, unsigned - amount)
    print("decimal mixed multiply", amount * unsigned, unsigned * amount)
    print(
        "decimal mixed divisions",
        amount / 4,
        1 / amount,
        amount // 3,
        5 // amount,
        amount % 3,
        5 % amount,
    )
    print("decimal mixed powers", amount ** 2, 2 ** amount)
    print("decimal mixed pair", divmod(amount, 3), divmod(5, amount))
    print(
        "decimal mixed compare",
        amount == 2,
        2 == amount,
        amount != 3,
        3 != amount,
        amount < 3,
        1 < amount,
        amount <= 2,
        2 <= amount,
        amount > 1,
        3 > amount,
        amount >= 2,
        2 >= amount,
        1 < amount < 3,
        max_word == decimal.Decimal("18446744073709551615.00"),
        decimal.Decimal("1e30") == large,
    )
    amount += 3
    amount -= 1
    amount *= 2
    amount /= 2
    amount //= 3
    amount %= 4
    amount **= 2
    print("decimal mixed augmented", amount)

    print(
        "decimal integer conversion",
        int(decimal.Decimal("-2.675")),
        int(decimal.Decimal("1e30")),
        int(decimal.Decimal("-1e-1000000000")),
        decimal.Decimal("-9223372036854775808.9").to_int(),
    )
    print(
        "decimal truth cast",
        bool(decimal.Decimal("0E+400")),
        bool(decimal.Decimal("-1E-400")),
    )
    print(
        "decimal float cast",
        float(decimal.Decimal("2.675")),
        float(decimal.Decimal("9007199254740993")),
        float(decimal.Decimal("9007199254740995")),
        float(decimal.Decimal("-1e-1000000000")),
        float(decimal.Decimal("1e1000000000")),
    )
    print(
        "decimal round",
        round(decimal.Decimal("2.5")),
        round(decimal.Decimal("-3.5")),
        round(decimal.Decimal("1e30")),
        round(decimal.Decimal("2.675"), uint64(2)),
        round(decimal.Decimal("2.685"), bigint(2)),
        round(decimal.Decimal("-15"), -1),
        round(decimal.Decimal("25"), -1),
    )
    for literal in ["9223372036854775808", "-9223372036854775809", "1e100000"]:
        try:
            print(decimal.Decimal(literal).to_int())
        except OverflowError:
            print("caught decimal int64 overflow")
    for places in ["9223372036854775808", "-9223372036854775809"]:
        try:
            print(round(decimal.Decimal("2.5"), bigint(places)))
        except ValueError:
            print("caught decimal round scale")

    auto first = decimal.Decimal("1.0")
    auto same = decimal.Decimal("1.00")
    auto minus = decimal.Decimal("-1.00")
    dict[Decimal, str] ledger = {first: "credit", minus: "debit"}
    ledger[same] = "updated"
    set[Decimal] keys = {
        first,
        same,
        minus,
        decimal.Decimal("-1"),
        zero,
        decimal.Decimal("0E+5"),
    }
    print(
        "decimal keys",
        len(ledger),
        ledger[decimal.Decimal(1)],
        ledger[decimal.Decimal(-1)],
        len(keys),
    )
    print(
        "decimal contains",
        decimal.Decimal("0") in keys,
        decimal.Decimal("2") in keys,
    )
    print(
        "decimal hashes",
        first.__hash__() == int64(1).__hash__(),
        minus.__hash__() == int64(-1).__hash__(),
        decimal.Decimal(max_word).__hash__() == max_word.__hash__(),
        decimal.Decimal("0E+1000000000").__hash__() == int64(0).__hash__(),
        decimal.Decimal("1.0500").__hash__() == decimal.Decimal("1.05").__hash__(),
        decimal.Decimal("1.00e1000000000").__hash__() == huge.__hash__(),
    )

    for literal in ["-1.50", "100", "1.23E+4", "0E+1", "0E-7", "0.000001", "1.03E-7"]:
        auto d = decimal.Decimal(literal)
        print(
            "decimal repr methods",
            d.normalize(),
            d.to_eng_string(),
            d.adjusted(),
            d.as_tuple(),
            d.as_integer_ratio(),
        )
    auto negs = decimal.Decimal("-1.0")
    print(
        "decimal compare methods",
        first.compare(other=decimal.Decimal(2)),
        first.compare_signal(same),
        first.compare_total(same),
        negs.compare_total(minus),
        negs.compare_total_mag(minus),
        first.same_quantum(negs),
        first.same_quantum(same),
    )
    print(
        "decimal extrema methods",
        first.min(same),
        first.max(same),
        first.max_mag(negs),
        first.min_mag(negs),
    )
    print(
        "decimal sign methods",
        minus.copy_abs(),
        first.copy_negate(),
        first.copy_sign(other=negs),
        zero.copy_sign(negs),
        minus.is_signed(),
        zero.is_signed(),
        minus.is_finite(),
        minus.is_canonical(),
        minus.radix(),
    )
    print(
        "decimal integral methods",
        decimal.Decimal("-2.9").to_integral(rounding="ROUND_CEILING"),
        decimal.Decimal("2.5").to_integral_exact(rounding="ROUND_UP"),
        decimal.Decimal("2.675").quantize(exp=decimal.Decimal("0.00")),
    )
    try:
        print(first.to_integral_exact(rounding="invalid"))
    except ValueError:
        print("caught exact integral mode")

    # #1858: exact reductions and stable sorting retain the first equal value.
    auto items = [
        decimal.Decimal("2.00"),
        decimal.Decimal("-1.0"),
        decimal.Decimal("2.0"),
        decimal.Decimal("3"),
    ]
    list[Decimal] empty = []
    print(
        "decimal sums",
        sum(items),
        sum(items, 3),
        sum(empty),
        sum([], decimal.Decimal("4.00")),
    )
    print("decimal positive exponent sum", sum([decimal.Decimal("1E+2")]))
    print(
        "decimal extrema",
        min(items),
        max(items),
        max(items[0], items[2]),
        min(items[0], items[2]),
        min(empty, default=decimal.Decimal("4.00")),
        max([], default=decimal.Decimal("5.00")),
    )
    print("decimal sorted", sorted(items), sorted(items, reverse=True))
    items.sort(reverse=True)
    print("decimal sort in place", items)
    print("decimal sort keys", sorted(["2.00", "2.0", "-3"], key=decimal_sort_key))
    try:
        print(min(empty))
    except ValueError:
        print("caught empty decimal minimum")

    print(
        "decimal exact operators",
        decimal.Decimal("123456789012345678901234567890") + 1,
    )
    print(
        "decimal explicit precision",
        decimal.Decimal(1).div(decimal.Decimal(3), prec=3),
    )
    auto amount_format = decimal.Decimal("1234.5")
    print(
        "decimal fixed formats",
        f"{amount_format:.2f}",
        f"{decimal.Decimal('1234567.891'):,.2F}",
        f"{amount_format:.2n}",
    )
    print(
        "inline prelude formats",
        f"{decimal.Decimal(2):.1f}",
        f"{fractions.Fraction(1, 2)}",
    )
    print(
        "decimal exact formats",
        f"{decimal.Decimal('0.1234'):.1%}",
        f"{decimal.Decimal('12345'):.3e}",
        f"{decimal.Decimal('0.0012345'):.3G}",
    )
    print(
        "decimal format padding",
        f"{decimal.Decimal('-12.345'):0=10.2f}",
        f"{amount_format:*^12.2f}",
        f"{amount_format:+.2f}",
    )
    print(
        "decimal format large",
        format(decimal.Decimal("123456789123456789123456.005"), ",.2f"),
    )
    print(
        "decimal format ties",
        format(decimal.Decimal("1.015"), ".2f"),
        format(decimal.Decimal("0"), ".2E"),
    )
    try:
        print(format(decimal.Decimal("1E+1000000000"), ".2f"))
    except ValueError:
        print("caught decimal format size")
    auto tiny_format = decimal.Decimal("-1E-1000000000")
    try:
        print(format(tiny_format, "f"))
    except ValueError:
        print("caught decimal fractional expansion")
    print(
        "decimal bounded tiny formats",
        f"{tiny_format:.2f}",
        f"{tiny_format:.2%}",
        f"{tiny_format:e}",
    )

    auto two = decimal.Decimal(2)
    auto ten = decimal.Decimal(10)
    print(
        "decimal elementary",
        two.sqrt(),
        decimal.Decimal(1).exp(),
        ten.ln(),
        decimal.Decimal(1000).log10(),
    )
    print(
        "decimal explicit math precision",
        two.sqrt(prec=3),
        two.sqrt(prec=3, rounding=decimal.ROUND_UP),
        ten.ln(prec=4),
        decimal.Decimal(1).exp(prec=4),
    )
    print(
        "decimal fused math",
        two.fma(other=decimal.Decimal(3), third=decimal.Decimal(1)),
        decimal.Decimal("9.999").fma(
            decimal.Decimal("9.999"),
            decimal.Decimal("-99.980001"),
            prec=3,
        ),
    )
    print(
        "decimal scale math",
        decimal.Decimal("1.5").scaleb(other=two),
        decimal.Decimal("0.00123").logb(),
        decimal.Decimal("0.0000").sqrt(),
    )
    auto exp_tiny = decimal.Decimal(-2500000000)
    auto dec_tiny = decimal.Decimal("1E-1000000000")
    auto subnormal = dec_tiny.scaleb(-two)
    print(
        "decimal underflow",
        exp_tiny.exp(),
        exp_tiny.exp(prec=3, rounding=decimal.ROUND_DOWN),
        exp_tiny.exp(prec=3, rounding=decimal.ROUND_UP),
        (-dec_tiny).scaleb(decimal.Decimal(-50)),
        dec_tiny.scaleb(decimal.Decimal(-10020), prec=10000).exponent(),
    )
    print("decimal subnormal", subnormal, subnormal.exponent(), subnormal + subnormal)
    try:
        print((-exp_tiny).exp())
    except OverflowError:
        print("caught decimal math overflow")
    for op in ["sqrt", "ln", "log10", "scaleb", "precision", "rounding"]:
        try:
            auto negative = decimal.Decimal(-1)
            if op == "sqrt":
                print(negative.sqrt())
            elif op == "ln":
                print(negative.ln())
            elif op == "log10":
                print(negative.log10())
            elif op == "scaleb":
                print(two.scaleb(decimal.Decimal("1.5")))
            elif op == "precision":
                print(two.sqrt(prec=0))
            else:
                print(two.sqrt(rounding="invalid"))
        except ValueError:
            print("caught decimal math", op)

    auto nan = decimal.Decimal("-nAn00042")
    auto snan = decimal.Decimal("sNaN007")
    auto inf = decimal.Decimal("+Inf")
    auto neginf = decimal.Decimal("-iNfInItY")
    auto negzero = decimal.Decimal("-0.00")
    auto zerod = decimal.Decimal("0.0")
    print(
        "decimal special values",
        nan,
        snan,
        inf,
        neginf,
        decimal.from_float(math.inf),
        decimal.from_float(math.nan),
    )
    print(
        "decimal classification",
        nan.is_qnan(),
        nan.is_nan(),
        snan.is_snan(),
        snan.is_finite(),
        inf.is_infinite(),
        neginf.is_signed(),
        negzero.is_zero(),
        bool(nan),
        bool(inf),
    )
    print(
        "decimal zero signs",
        negzero + negzero,
        negzero + zerod,
        negzero * decimal.Decimal(2),
        negzero / decimal.Decimal(-2),
        negzero.normalize(),
        negzero.as_tuple(),
    )
    print(
        "decimal zero copies",
        zerod.copy_negate(),
        negzero.copy_abs(),
        zerod.copy_sign(neginf),
        negzero.sqrt(),
        decimal.Decimal("-0.01").quantize(exp=decimal.Decimal(1)),
    )
    print(
        "decimal special arithmetic",
        inf + two,
        neginf - two,
        inf * -two,
        two / inf,
        two // inf,
        two % inf,
        neginf.exp(),
        zerod.ln(),
    )
    print(
        "decimal special ordering",
        nan == nan,
        nan != nan,
        neginf < two,
        inf > two,
        negzero == zerod,
        negzero.compare_total(zerod),
        nan.compare(two),
        two.max(nan),
    )
    print(
        "decimal special formatting",
        f"{inf:+8F}",
        f"{nan:>8f}",
        repr(snan),
        neginf.to_eng_string(),
    )
    print(
        "decimal special scale",
        inf.same_quantum(neginf),
        nan.same_quantum(snan),
        zerod.same_quantum(inf),
    )
    dict[Decimal, int64] nan_keys = {nan: 23}
    print(
        "decimal quiet NaN keys",
        nan_keys[nan],
        decimal.Decimal("-NaN42") in nan_keys,
    )

    for op in ["signaling arithmetic", "signaling equality", "unordered comparison", "infinite difference", "infinite product", "zero over zero", "invalid quantize", "nonfinite tuple", "nonfinite JSON"]:
        try:
            if op == "signaling arithmetic":
                print(snan + two)
            elif op == "signaling equality":
                print(snan == nan)
            elif op == "unordered comparison":
                print(nan < two)
            elif op == "infinite difference":
                print(inf - inf)
            elif op == "infinite product":
                print(inf * zerod)
            elif op == "zero over zero":
                print(zerod / negzero)
            elif op == "invalid quantize":
                print(inf.quantize(exp=decimal.Decimal(1)))
            elif op == "nonfinite tuple":
                print(nan.as_tuple())
            else:
                print(json.dumps(JsonValue.Decimal(inf)))
        except ValueError:
            print("caught decimal special", op)

    try:
        print(int(inf))
    except OverflowError:
        print("caught infinite integer conversion")

    try:
        print(snan.__hash__())
    except TypeError:
        print("caught signaling NaN hash")

def decimal_sort_key(str value) -> Decimal:
    return decimal.Decimal(value)

# === case: divide_by_zero_caught ===
# Golden fixture: integer divide-by-zero raised inside `try` is caught by
# `except` and execution continues (EXC-3, D-0007). Both `//` and `%` by zero
# unwind through the same exception machinery as `raise` (`zap_panic`), so the
# handler binds the exception object (the message), `finally` runs, and control
# falls through past the try.
def c3_main() -> int64:
    int64 z = 0
    try:
        print("before")
        auto q = 7 // z
        print(q)
    except Exception as e:
        print("caught div")
        print(e)
    finally:
        print("cleanup")
    try:
        auto r = 7 % z
        print("unreached")
    except Exception as e:
        print("caught mod")
    print("after")
    return 0

# === case: duration ===
# Golden fixture: the reconciled `Duration` type (#1047, D-0227). Deterministic
# (no clocks): construction, the D-0047 dunder operators (+/-/*/comparisons),
# the unit converters, and the datetime bridge (datetime.add takes a Duration,
# datetime.diff returns one). Identical under both collectors.


def c4_main():
    auto s = time.seconds(2)
    auto ms = time.millis(500)
    print(s.nanos)  # 2000000000
    print(ms.nanos)  # 500000000

    # Operators (Duration op Duration; scalar scaling; comparisons).
    auto sum = s + ms
    print(sum.nanos)  # 2500000000
    auto delta = s - ms
    print(delta.nanos)  # 1500000000
    auto scaled = ms * 3
    print(scaled.nanos)  # 1500000000
    print(s < ms)  # False
    print(ms < s)  # True
    print(s == time.seconds(2))  # True

    # Converters (Duration -> float unit).
    print(time.to_seconds(s))  # 2.0
    print(time.to_millis(ms))  # 500.0
    print(time.to_micros(time.micros(7)))  # 7.0

    # datetime bridge: add takes a Duration, diff returns one.
    auto dt = datetime.from_timestamp(1609459200)  # 2021-01-01T00:00:00
    auto dt2 = datetime.add(dt, time.seconds(90061))  # +1d 01:01:01
    print(datetime.format(dt2))  # 2021-01-02T01:01:01
    auto d = datetime.diff(dt2, dt)
    print(d.nanos)  # 90061000000000
    print(time.to_seconds(d))  # 90061.0

    # A sub-second Duration truncates in whole-second datetime math.
    auto dt3 = datetime.add(dt, time.millis(1500))  # 1.5s -> 1s
    print(datetime.to_timestamp(dt3))  # 1609459201

# === case: float_div_zero_raises ===
# Golden (epic #374, #743 decision): float division by zero raises a catchable
# ZeroDivisionError (CPython parity), not IEEE inf. A runtime zero divisor forces
# the guarded helper (zap_fdiv); a literal nonzero divisor stays an inline fdiv.
def c5_main():
    f64 z = 0.0
    try:
        print(1.0 / z)
    except Exception as e:
        print("caught")

# === case: float_format_wide ===
# Golden (epic #374, B5): a float format spec wider than the old fixed buffer is
# not truncated. `{1.0:.100f}` renders "1." followed by 100 fractional digits
# (all zeros, since 1.0 is exact) = 102 characters; before the dynamic-buffer fix
# it was cut off near 95.
def c6_main():
    auto s = f"{1.0:.100f}"
    print(len(s))

# === case: float_shortest_repr ===
# Golden (epic #374, B1): str(float) is the shortest round-trip decimal (CPython
# repr), replacing the old 6-significant-digit %g. Covers a repeating fraction,
# the 0.1+0.2 classic, the fixed-vs-exponent threshold (1e15 fixed, 1e16
# exponent; 1e-4 fixed, 1e-5 exponent), signed zero, and the double extremes.
def c7_main():
    print(str(1.0 / 3.0))
    print(str(0.1 + 0.2))
    print(str(1e15))
    print(str(1e16))
    print(str(0.0001))
    print(str(0.00001))
    print(str(-0.0))
    print(str(5e-324))
    print(str(1.7976931348623157e308))

# === case: floored_modulo ===
# Golden fixture: integer `%` uses Python floored modulo (I#381, D-0024) — the
# result takes the sign of the divisor, consistent with floored `//`. The four
# sign combinations below match CPython, and the identity
# `a == (a // b) * b + (a % b)` holds for each pair.
def c8_main():
    # (-, +), (+, -), (-, +), (+, -): result has the sign of the divisor.
    print(-7 % 2)
    print(7 % -2)
    print(-1 % 3)
    print(9 % -4)
    # Plain positive case is unchanged.
    print(7 % 3)
    # Identity `a == (a // b) * b + (a % b)` across every sign combination.
    print(-7 // 2 * 2 + -7 % 2)
    print(7 // -2 * -2 + 7 % -2)
    print(-1 // 3 * 3 + -1 % 3)
    print(9 // -4 * -4 + 9 % -4)
    print(7 // 3 * 3 + 7 % 3)

# === case: hex_codec ===
# Golden fixture: bytes<->hex encode/decode (ticket #337). Lowercase hex, even
# length, round-trips through decode and back.
def c9_main():
    print(hex.encode(b"foobar"))  # 666f6f626172
    print(hex.encode(bytes([0, 255, 16])))  # 00ff10
    print(hex.encode(hex.decode("deadbeef")))  # deadbeef
    print(str(hex.decode("68656c6c6f"), "utf-8"))  # hello
    auto d = hex.decode("00ff10")
    print(d[1])  # 255
    print(len(d))  # 3

# === case: int32_decimal ===
# Golden fixture: an `int32` renders as a DECIMAL in every position (#709),
# fixing the symmetric half of the pre-#709 conflation where an `int32` scalar
# or struct field rendered as a *character* (because `int32` shared `Ty::I32`
# with `char` and the value renderer mapped `Ty::I32` to the char form). Now
# `char` is distinct, so `int32` flows through the integer renderer
# (`zap_i64_to_str`) as a plain decimal — as a scalar, a struct field, a tuple
# element, a list element, and a dict value.
struct Box:
    int32 n
    char c

def c10_main():
    int32 x = 72
    print(x)  # 72
    print(str(x))  # 72
    print(f"{x}")  # 72
    # A struct with both an int32 and a char field: the int32 is a decimal, the
    # char is quoted — proving the two no longer alias.
    auto b = Box(n=65, c=char(90))
    print(b)  # Box(n=65, c='Z')
    # A tuple mixing an int32 and a char.
    auto t = (x, char(90))
    print(t)  # (72, 'Z')
    list[int32] ns = [72, 65]
    print(ns)  # [72, 65]
    dict[str, int32] d = {"k": 90}
    print(d)  # {'k': 90}

# === case: int8_int16_scalars ===
# Golden fixture: int8 / int16 as first-class signed narrow scalar value types
# (#1654, decisions/lang/1654-fixed-width-integer-semantics.md).
#
# int8/int16 are the signed mirrors of uint8/uint16. Fixed-width integer
# arithmetic is width-stable and wraps at the operand width (two's-complement),
# so a same-width op stays that width and wraps, a mixed-width op widens to the
# larger operand, and an untyped literal adopts the concrete operand's width.
# This pins the RUNTIME behaviour the full LLVM+codegen CI job observes (local
# LLVM is unavailable); the arithmetic-wrap narrowing itself is I#1677, which
# already covers I8/I16.

def c11_main():
    # Same-width int8 add overflows past 127 and wraps (100 + 50 = 150 -> -106).
    int8 a = 100
    int8 b = 50
    print(a + b)  # -106   (150 - 256)

    # Subtraction underflows past -128 and wraps (-100 - 100 = -200 -> 56).
    int8 c = -100
    int8 d = 100
    print(c - d)  # 56     (-200 + 256)

    # An untyped literal adopts the int8 operand width, then wraps (100 * 2).
    int8 e = 100
    print(e * 2)  # -56    (200 - 256)

    # Two negative int8 operands wrap on underflow (-100 + -50 = -150 -> 106).
    int8 f = -100
    int8 g = -50
    print(f + g)  # 106    (-150 + 256)

    # A literal in int8 arithmetic adopts the width and wraps (120 + 10 = 130).
    int8 base = 120
    print(base + 10)  # -126   (130 - 256)

    # Explicit int8() is the wrap escape hatch (C-cast semantics).
    print(int8(300))  # 44     (300 mod 256)
    print(int8(-130))  # 126    (-130 + 256)

    # The counter idiom keeps the int8 width and wraps on overflow.
    int8 cnt = 127
    cnt += 1
    print(cnt)  # -128   (128 - 256)

    # int16 same-width add overflows past 32767 and wraps.
    int16 p = 30000
    int16 q = 30000
    print(p + q)  # -5536  (60000 - 65536)

    # Two negative int16 operands wrap on underflow.
    int16 r = -30000
    int16 s = -30000
    print(r + s)  # 5536   (-60000 + 65536)

    # Explicit int16() wrap.
    print(int16(70000))  # 4464   (70000 mod 65536)

    # Mixed int8 + int16 widens to int16; 30100 fits, so no wrap.
    int8 m8 = 100
    int16 m16 = 30000
    print(m8 + m16)  # 30100

    # Implicit widening up the signed tower sign-extends (no wrap).
    int8 w = -5
    int32 wc = w
    print(wc)  # -5
    int16 ww = -5
    int64 wd = ww
    print(wd)  # -5

    # Comparison yields bool, at the narrow width.
    int8 ca = int8(5)
    int8 cb = int8(10)
    print(ca < cb)  # True

# === case: int_base_bytes_print ===
# Golden fixture: overload-parity batch A (#1458) — int(s, base), bytes(int),
# and print() formatting kwargs (sep=/end=/file=/flush=).


def c12_main():
    # --- int(s, base): base 2..=36, or base 0 to auto-detect a prefix ---
    print(int("ff", 16))  # 255
    print(int("0b1010", 0))  # 10  (prefix auto-detected)
    print(int("777", 8))  # 511
    print(int("z", 36))  # 35
    print(int("  101  ", 2))  # 5   (surrounding whitespace, binary 101)
    print(int("0xFF", 16))  # 255 (explicit prefix accepted in base 16)
    print(int("-10", 2))  # -2
    print(int("42", 0))  # 42  (base 0, no prefix -> decimal)
    try:
        auto _a = int("", 10)
    except ValueError:
        print("int-empty:valueerror")
    try:
        auto _b = int("2", 2)
    except ValueError:
        print("int-baddigit:valueerror")
    try:
        auto _c = int("10", 37)
    except ValueError:
        print("int-badbase:valueerror")

    # --- bytes(int): n zero bytes; negative -> ValueError ---
    print(len(bytes(0)))  # 0
    print(len(bytes(4)))  # 4
    try:
        auto _z = bytes(-1)
    except ValueError:
        print("bytes-neg:valueerror")

    # --- print(sep=, end=, flush=) ---
    print("a", "b", sep=", ")  # a, b
    print("x", end="")
    print("y")  # xy  (previous print wrote no newline)
    print("a", "b", "c", sep="-", end="!\n")  # a-b-c!
    print(end="end-only\n")  # end-only  (no positionals, custom end)
    print(1, 2, 3, sep="")  # 123
    print("flushed", flush=True)  # flushed  (flush is a no-op here)

    # --- print(file=fd): write to an int64 fd, read it back ---
    auto d = fs.mkdtemp()
    auto f = os.path_join(d, "p.txt")
    auto w = io.open(f, "w")
    print("to-file", end="", file=w)
    io.close_fd(w)
    auto r = io.open(f, "r")
    print("file:" + io.read(r, 100))  # file:to-file
    io.close_fd(r)
    fs.rmtree(d)

# === case: int_pow_negative_raises ===
# Golden (#2177, epic #374/B2): the residual divergence after #2177. A
# *statically-constant* negative exponent now promotes `int ** int` to a float
# (`2 ** -1 == 0.5`, matching CPython — see tests/diff/int_pow_neg_exponent.zap),
# but a *runtime*-valued negative exponent cannot change the static result type
# (`int` is a wrapping int64, D-0019), so it stays integer and raises a catchable
# ValueError instead. This pins that runtime path: `e` is a variable, so `2 ** e`
# keeps the integer `zap_ipow` helper and the negative value raises at runtime.
# Promote the base to a float (`2.0 ** e`) for a real negative power. See
# decisions/lang/2177-int-pow-negative-exponent.md.
def c13_main():
    int64 e = -1
    try:
        print(2 ** e)
    except ValueError as ex:
        print("caught")

# === case: intmin_floordiv_wrap ===
# Golden (epic #374, issue #742): INT64_MIN // -1 and INT64_MIN % -1 are defined
# under Zap's wrapping int64 (D-0019) and do NOT abort the process. The hardware
# `idiv` traps on MIN/-1, so zap_ifloordiv/zap_imod special-case it: the quotient
# wraps to INT64_MIN and the remainder is 0. CPython differs (arbitrary-width
# int); see tests/diff/probe_other_intmin_floordiv.zap.
def c14_main():
    int64 lo = -9223372036854775807 - 1
    print(lo)
    print(lo // -1)
    print(lo % -1)

# === case: math_fma ===
# Golden fixture: the explicit `math.fma(x, y, z)` builtin (#946, D-0196) — a
# single rounding of `x*y + z`, bit-identical across targets (hardware FMA where
# present, correctly-rounded libm `fma` otherwise), independent of the implicit
# `--fp` contraction policy. Values chosen to be exactly representable so the
# output is deterministic on every platform.

def c15_main():
    print(math.fma(2.0, 3.0, 4.0))  # 10.0
    print(math.fma(0.5, 0.5, 0.0))  # 0.25
    print(math.fma(-1.0, 1.0, 1.0))  # 0.0
    print(math.fma(1.5, 2.0, 0.5))  # 3.5
    print(int64(math.fma(10.0, 10.0, 5.0)))  # 105

# === case: math_module ===
# Golden fixture: the `math` stdlib module (ticket #98, D-0056). Constants are
# attributes (`math.pi`); functions are libm-backed and operate on float64
# (integer arguments widen). `import math` is accepted but optional. Scalar
# floats print via `str()` as the shortest round-trip decimal (CPython repr;
# I#374/B1), integral values keeping a trailing `.0`. Boolean predicates
# (`isnan`/`isinf`) are exercised through `if` rather than printed directly.

def c16_main():
    print(math.sqrt(2.0))  # 1.4142135623730951
    print(math.pow(2.0, 10.0))  # 1024.0
    print(math.floor(3.7))  # 3.0
    print(math.ceil(3.2))  # 4.0
    print(math.trunc(-2.9))  # -2.0
    print(math.hypot(3.0, 4.0))  # 5.0
    print(math.fabs(-5.5))  # 5.5
    print(math.fmod(7.0, 3.0))  # 1.0
    print(math.pi)  # 3.141592653589793
    print(int64(math.log2(8.0)))  # 3
    print(int64(math.round(2.5)))  # 3 (round-half-away-from-zero)
    print(int64(math.sqrt(16)))  # 4 (int argument widens)
    if math.isnan(math.nan) and math.isinf(math.inf):
        print(100)
    else:
        print(0)

# === case: shift_overflow_defined ===
# Golden (epic #374, #740): a shift count >= the int64 width is defined under
# wrapping int64, not LLVM poison. `1 << 64` shifts all bits out -> 0; arithmetic
# `-1 >> 100` saturates to the sign bit -> -1. Runtime counts force the guarded
# helper (zap_ishl/zap_ishr); CPython would use bigint for `1 << 64`.
def c17_main():
    int64 big = 64
    int64 wide = 100
    int64 neg = -1
    print(1 << big)
    print(neg >> wide)

# === case: shift_valuerror_negative ===
# Golden (epic #374, #740): a negative shift count raises a catchable ValueError
# (CPython parity), not a poison value from an unmasked shift. A runtime count
# forces the guarded helper path (a literal in 0..63 stays an inline shift).
def c18_main():
    int64 n = -1
    try:
        print(1 << n)
    except ValueError as e:
        print("caught")

# === case: statistics_module ===
# Golden fixture: the `statistics` module (#980, D-0243, epic #966) — the
# ergonomic scalar-list descriptive-statistics surface (Python `statistics`).
# Compatibility coverage for #1824. The existing printed checks are followed
# by assertions for typed errors, iterable input, and binary64 edge cases.

def c19_main():
    # --- means (exact where representable) ---
    print(
        "mean",
        statistics.mean([1.0, 2.0, 3.0, 4.0]),
        statistics.mean([1, 2, 3, 4, 5]),
    )
    # fmean is Shewchuk-exact: ten 0.1s average to exactly 0.1 (a naive mean drifts).
    auto tenths = [0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1]
    print("fmean", statistics.fmean([1.0, 2.0, 3.0, 4.0]), statistics.fmean(tenths))
    print("hmean_exact", statistics.harmonic_mean([2.0, 2.0, 2.0]))

    # --- order statistics (exact) ---
    print(
        "median",
        statistics.median([1.0, 2.0, 3.0]),
        statistics.median([1.0, 2.0, 3.0, 4.0]),
    )
    print(
        "median_lohi",
        statistics.median_low([1.0, 2.0, 3.0, 4.0]),
        statistics.median_high([1.0, 2.0, 3.0, 4.0]),
        statistics.median_low([1.0, 2.0, 3.0]),
        statistics.median_high([1.0, 2.0, 3.0]),
    )
    # mode returns the first value with the maximal count (first-appearance order
    # on a tie), retaining the input element type.
    print(
        "mode",
        statistics.mode([1.0, 1.0, 2.0, 3.0, 3.0, 3.0]),
        statistics.mode([1.0, 1.0, 2.0, 2.0]),
        statistics.mode([5, 5, 5, 1]),
        statistics.mode([1.0, 2.0, 3.0]),
    )
    print("multimode_ties", statistics.multimode([1.0, 1.0, 2.0, 2.0, 3.0]))
    print("multimode_all", statistics.multimode([1.0, 2.0, 3.0]))
    # multimode on empty data is [] (does not raise).
    list[float] empty = []
    print("multimode_empty", statistics.multimode(empty))

    # --- spread (exact) ---
    print(
        "variance",
        statistics.variance([1.0, 2.0, 3.0, 4.0, 5.0]),
        statistics.pvariance([1.0, 2.0, 3.0, 4.0, 5.0]),
    )
    print("variance_xbar", statistics.variance([1.0, 2.0, 3.0], xbar=2.0))
    print("pvariance_mu", statistics.pvariance([2.0, 4.0], mu=3.0))

    # --- quantiles (exact quarters) ---
    print("q_default", statistics.quantiles([1.0, 2.0, 3.0, 4.0]))
    print("q_excl", statistics.quantiles([1.0, 2.0, 3.0, 4.0], n=4, method="exclusive"))
    print("q_incl", statistics.quantiles([1.0, 2.0, 3.0, 4.0], n=4, method="inclusive"))
    # `n=` interior default filled when only `method=` is given by keyword.
    print("q_incl_defn", statistics.quantiles([1.0, 2.0, 3.0, 4.0], method="inclusive"))

    # --- relationships (exact) ---
    print("cov", statistics.covariance([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]))
    print(
        "corr",
        statistics.correlation([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]),
        statistics.correlation([1.0, 2.0, 3.0], [3.0, 2.0, 1.0]),
    )
    auto slope, intercept = statistics.linear_regression(
        [1.0, 2.0, 3.0],
        [2.0, 4.0, 6.0],
    )
    print("linreg", slope, intercept)
    auto pslope, pintercept = statistics.linear_regression(
        [1.0, 2.0],
        [2.0, 4.0],
        proportional=True,
    )
    print("linreg_prop", pslope, pintercept)

    # --- irrational / sqrt / log results via isclose (deterministic) ---
    if math.isclose(statistics.geometric_mean([1.0, 2.0, 4.0, 8.0]), 2.82842712474619):
        print("geomean_ok")
    if math.isclose(statistics.geometric_mean([4.0, 9.0]), 6.0):
        print("geomean_exact_ok")
    if math.isclose(statistics.harmonic_mean([1.0, 2.0, 4.0]), 1.7142857142857142):
        print("hmean_ok")
    auto sd = statistics.stdev([1.0, 2.0, 3.0, 4.0, 5.0])
    auto psd = statistics.pstdev([1.0, 2.0, 3.0, 4.0, 5.0])
    if math.isclose(sd, 1.5811388300841898) and math.isclose(psd, 1.4142135623730951):
        print("stdev_ok")
    if math.isclose(statistics.stdev([1.0, 2.0, 3.0], xbar=2.0), 1.0):
        print("stdev_xbar_ok")

    # --- raising paths (catchable ValueError) ---
    try:
        auto b0 = statistics.mean(empty)
        print(b0)
    except ValueError:
        print("mean_empty")
    try:
        auto b1 = statistics.mode(empty)
        print(b1)
    except ValueError:
        print("mode_empty")
    try:
        auto b2 = statistics.variance([1.0])
        print(b2)
    except ValueError:
        print("variance_one")
    try:
        auto b3 = statistics.stdev([1.0])
        print(b3)
    except ValueError:
        print("stdev_one")
    try:
        auto b4 = statistics.geometric_mean([1.0, -2.0])
        print(b4)
    except ValueError:
        print("geomean_nonpos")
    try:
        auto b8 = statistics.quantiles([1.0, 2.0], n=0)
        print(b8)
    except ValueError:
        print("quantiles_n0")
    try:
        auto b9 = statistics.quantiles([1.0, 2.0, 3.0], method="bogus")
        print(b9)
    except ValueError:
        print("quantiles_method")
    try:
        auto b10 = statistics.covariance([1.0], [1.0])
        print(b10)
    except ValueError:
        print("cov_one")
    try:
        auto b11 = statistics.covariance([1.0, 2.0], [1.0, 2.0, 3.0])
        print(b11)
    except ValueError:
        print("cov_mismatch")
    try:
        auto b12 = statistics.correlation([1.0, 1.0, 1.0], [1.0, 2.0, 3.0])
        print(b12)
    except ValueError:
        print("corr_constant")
    try:
        auto b13 = statistics.linear_regression([1.0, 1.0], [1.0, 2.0])
        print(b13)
    except ValueError:
        print("linreg_constant")
    c19_supplied_centres()
    c19_extreme_values()
    c19_accurate_values()
    c19_mode_counts()
    c19_selection_types()
    c19_statistics_errors_and_edges()
    c19_iterable_data()
    c19_optional_centres(None, 1.0)
    c19_optional_centres(Optional.Some(0.0), 7.0)
    assert statistics.pvariance([1, 1], mu=None) == 0.0
    assert statistics.stdev([1, 2, 3], None) == 1.0
    assert statistics.pstdev([1, 1], None) == 0.0


def c19_supplied_centres():
    auto floats = [1.0, 2.0, 3.0]
    auto ints = [1, 2, 3]
    assert statistics.variance(floats, xbar=0.0) == 7.0
    assert statistics.stdev(floats, xbar=0.0) == math.sqrt(7.0)
    assert statistics.pvariance(floats, mu=0.0) == 14.0 / 3.0
    assert math.isclose(statistics.pstdev(floats, mu=0.0), math.sqrt(14.0 / 3.0))
    assert statistics.variance(ints, 0) == 7.0
    assert statistics.stdev(ints, 0) == math.sqrt(7.0)
    assert statistics.pvariance(ints, 0) == 14.0 / 3.0
    assert math.isclose(statistics.pstdev(ints, 0), math.sqrt(14.0 / 3.0))
    assert statistics.variance(floats, 2.0) == statistics.variance(floats)
    assert statistics.stdev(ints, 2) == statistics.stdev(ints)
    assert statistics.pvariance(floats, 2.0) == statistics.pvariance(floats)
    assert statistics.pstdev(ints, 2) == statistics.pstdev(ints)
    assert statistics.pvariance([5], 0.0) == 25.0
    assert statistics.pstdev([5.0], -1.0) == 6.0
    try:
        print(statistics.variance([5], 0.0))
        assert False
    except ValueError:
        pass
    try:
        print(statistics.stdev([5.0], 0.0))
        assert False
    except ValueError:
        pass


def c19_optional_centres(Optional[float64] centre, float64 expected):
    assert statistics.variance([1, 2, 3], xbar=centre) == expected


def c19_mode_counts():
    list[int] increasing = []
    for i in range(80000):
        increasing.append(i)
    assert statistics.mode(increasing) == 0
    auto modes = statistics.multimode(increasing)
    assert len(modes) == 80000
    assert modes[0] == 0
    assert modes[-1] == 79999
    assert statistics.mode([9, 3, 3, 9]) == 9
    assert statistics.multimode([9, 3, 3, 9, 4]) == [9, 3]
    assert statistics.multimode([-0.0, 2.0, 0.0]) == [0.0]


def c19_iterable_data():
    assert statistics.mean(data=(1, 2, 3)) == 2.0
    assert statistics.mean(xs={1, 2, 3}) == 2.0
    assert statistics.mean(data=range(1, 10, 2)) == 5.0
    auto xs = [1.0, 2.0, 3.0]
    assert statistics.fmean((x * 2.0 for x in xs)) == 4.0
    auto iterator = iter([4, 5, 6])
    assert next(iterator) == 4
    assert statistics.mean(iterator) == 5.5
    assert statistics.mean([True, False, True]) == 2.0 / 3.0
    assert statistics.covariance(x=(1, 2, 3), y=range(2, 8, 2)) == 2.0
    try:
        print(statistics.mean(iter(range(0))))
        assert False
    except ValueError:
        pass


def c19_selection_types():
    auto ids = [1700000000000000001, 1700000000000000002, 1700000000000000002, 7, 7, 7]
    int64 most = statistics.mode(ids)
    assert most == 7
    list[int64] tied = statistics.multimode((1700000000000000001, 1700000000000000002))
    assert tied == [1700000000000000001, 1700000000000000002]
    int64 low = statistics.median_low([1700000000000000002, 1700000000000000001])
    assert low == 1700000000000000001
    assert statistics.median_high(ids) == 1700000000000000001
    str word = statistics.mode(["red", "blue", "r" + "ed"])
    assert word == "red"
    assert statistics.median_low(["é", "b", "a", "c"]) == "b"
    assert statistics.median_high(["é", "b", "a", "c"]) == "c"
    assert statistics.median_low(("c", "a", "b")) == "b"
    assert statistics.multimode(["b", "a", "b", "a", "c"]) == ["b", "a"]
    assert statistics.multimode("aabbbbccddddeeffffgg") == list("bdf")
    assert statistics.mode([False, True, True])
    assert not statistics.median_low([True, False])
    assert statistics.median_high([True, False])
    assert statistics.mode([b"b", b"a", b"b"]) == b"b"
    assert statistics.median_low([b"b", b"a"]) == b"a"
    assert statistics.median_high([b"b", b"a"]) == b"b"
    list[str] empty = []
    assert len(statistics.multimode(empty)) == 0


def c19_statistics_errors_and_edges():
    list[float64] empty = []
    assert statistics.quantiles([5.0]) == [5.0, 5.0, 5.0]
    assert statistics.quantiles([5], method="inclusive", n=2) == [5.0]
    assert len(statistics.quantiles([5], n=1)) == 0
    assert statistics.harmonic_mean([0.0, 1.0]) == 0.0
    assert statistics.geometric_mean([0.0, 1.0]) == 0.0
    assert math.isnan(statistics.harmonic_mean([math.nan, 1.0]))
    assert math.isnan(statistics.geometric_mean([math.nan, 1.0]))
    assert math.isnan(statistics.mode([math.nan, 1.0]))
    auto most = statistics.multimode([1.0, math.nan, math.nan])
    assert len(most) == 3
    assert most[0] == 1.0
    assert math.isnan(most[1])
    assert math.isnan(most[2])
    try:
        print(statistics.mean(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.fmean(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.geometric_mean(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.harmonic_mean(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.median(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.median_low(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.median_high(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.mode(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.variance([1]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.stdev([1]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.pvariance(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.pstdev(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.quantiles(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.quantiles([1, 2], n=0))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.quantiles([1, 2], method="invalid"))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.covariance([1], [1, 2]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.correlation([1, 1], [1, 2]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.linear_regression([1, 1], [1, 2]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.geometric_mean([0, -1]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.harmonic_mean([0, -1]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        raise statistics.StatisticsError("test")
    except StatisticsError:
        pass
    try:
        raise StatisticsError("test")
    except ValueError:
        pass


def c19_extreme_values():
    assert statistics.mean([math.inf, 1.0]) == math.inf
    assert statistics.mean([-math.inf, 1.0]) == -math.inf
    assert math.isnan(statistics.mean([math.inf, -math.inf]))
    assert math.isnan(statistics.mean([math.nan, 5.0]))
    assert statistics.mean([1e308, 1e308]) == 1e308
    assert statistics.mean([1e308, 3.0, -1e308]) == 1.0
    assert statistics.geometric_mean([math.inf, 1.0]) == math.inf
    assert math.isnan(statistics.geometric_mean([0.0, math.inf]))
    assert statistics.harmonic_mean([1e-320, 1.0]) == 0.0
    assert statistics.harmonic_mean([1e-320]) == 1e-320
    assert statistics.harmonic_mean([math.inf, 1.0]) == 2.0
    assert statistics.variance([math.inf, 1.0]) == math.inf
    assert statistics.pvariance([-math.inf, 1.0]) == -math.inf
    assert math.isnan(statistics.stdev([math.nan, 1.0]))
    assert statistics.pstdev([-math.inf, 1.0]) == math.inf
    assert statistics.stdev([1e200, -1e200]) == 1.414213562373095e200
    assert statistics.pstdev([1e200, -1e200]) == 1e200
    assert statistics.stdev([1e-200, 2e-200]) == 7.071067811865475e-201
    assert statistics.pstdev([1e-200, 2e-200]) == 5e-201
    assert math.isclose(
        statistics.correlation([1e100, 2e100, 3e100], [1e100, 2e100, 3e100]),
        1.0,
    )
    assert math.isclose(
        statistics.correlation([1e-100, 2e-100, 3e-100], [3e-100, 2e-100, 1e-100]),
        -1.0,
    )
    try:
        print(statistics.variance([1e200, -1e200]))
        assert False
    except OverflowError:
        pass
    try:
        print(statistics.pvariance([1e200, -1e200]))
        assert False
    except OverflowError:
        pass


def c19_accurate_values():
    assert statistics.mean([0.1, 0.2, 0.3]) == 0.2
    assert statistics.mean([1.1, 2.2, 3.3]) == 2.2
    assert statistics.harmonic_mean([40.0, 60.0]) == 48.0
    assert statistics.pvariance([1.1, 2.2, 3.3]) == 0.8066666666666664
    assert statistics.variance([0.1, 0.2, 0.4]) == 0.023333333333333334
    assert statistics.stdev([0.1, 0.2, 0.4]) == 0.15275252316519466
    auto slope, intercept = statistics.linear_regression(
        [0.1, 0.2, 0.4],
        [0.1, 0.2, 0.3],
    )
    assert slope == 0.6428571428571428
    assert intercept == 0.04999999999999999
    auto large = [1152921504606846976, 1152921504606846977, 1152921504606846978]
    assert statistics.variance(large) == 1.0
    assert statistics.pvariance(large, mu=1152921504606846977) == 2.0 / 3.0
    uint64 exact_centre = 1152921504606846977
    assert statistics.variance(large, xbar=exact_centre) == 1.0
    assert statistics.stdev(large) == 1.0
    assert statistics.covariance(large, [1, 2, 3]) == 1.0
    assert statistics.covariance(large, large) == 1.0
    assert statistics.correlation(large, [3, 2, 1]) == -1.0
    auto large_slope, large_intercept = statistics.linear_regression(large, [1, 2, 3])
    assert large_slope == 1.0
    assert large_intercept == -1152921504606846976.0

# === case: unsigned_index ===
# Golden fixture: integer and unsigned subscript indices (#552 follow-up).
#
# A subscript index of any integer width auto-promotes to the 64-bit index word:
# a signed index sign-extends (so a negative index is from-the-end, Python
# `[-1]`), an unsigned index zero-extends (always a non-negative offset, so a
# high byte like 200 is never mistaken for a negative index). Covers `list` and
# `array[uint8]` element get *and* set, across every small integer width and
# `usize`. Values are chosen to format exactly.

def c20_main():
    list[int64] xs = [10, 20, 30, 40, 50]

    int32 a = 2
    xs[a] = 99  # int32 index, store
    print(xs[a])  # 99

    uint8 b = 1
    print(xs[b])  # 20   uint8 index (zero-extended, never negative)

    uint16 c = 4
    print(xs[c])  # 50

    uint32 d = 3
    print(xs[d])  # 40

    int32 neg = -1
    print(xs[neg])  # 50   negative signed index = from the end (unchanged)

    usize n = 0
    print(xs[n])  # 10   usize index

    # An unsigned index zero-extends, so it is never read as from-the-end. A
    # `uint64`/`usize` above INT64_MAX reinterprets to a negative int64 with the
    # *same bits* as a signed negative index, but must NOT wrap from the end: it
    # exceeds any real length, so it raises a catchable IndexError. `uint64(-1)`
    # is bit-identical to the int64 `-1` of `neg` above, yet behaves oppositely.
    uint64 huge = uint64(-1)  # 2**64 - 1
    try:
        print(xs[huge])  # not xs[-1]; overflow is clamped out of range
    except Exception as e:
        print(e)  # list index 9223372036854775807 out of range (len 5)

    # A small uint64 index is unaffected — a normal non-negative offset.
    uint64 small = 3
    print(xs[small])  # 40

    # array[uint8] (dense bytes) indexed and stored through unsigned/signed indices.
    array[uint8] buf = array[uint8]([5, 6, 7, 8])
    uint16 i = 2
    print(buf[i])  # 7
    int32 j = 1
    buf[j] = 200
    print(buf[j])  # 200

# === case: unsigned_ints ===
# Golden fixture: unsigned integer types (#552, D-0019 amendment).
#
# Reintroduced for C FFI (#539) and array dtypes. This fixture pins the runtime
# semantics that only the full LLVM+codegen CI job can observe (local LLVM is
# unavailable): unsigned printing (no phantom sign; uint64 above INT64_MAX shows
# its true magnitude), two's-complement wraparound on narrowing, unsigned
# division/modulo/comparison/shift that differ from the signed ops, and the
# explicit cross-sign conversions. Every width maximum is built with `uintN(-1)`
# (a C reinterpret cast) so no 64-bit-unsigned decimal literal is needed.
#
# Fixed-width integer arithmetic is WIDTH-STABLE and wraps at the operand width
# (#1654, decisions/lang/1654-fixed-width-integer-semantics.md; supersedes the
# promote-to-64 clause of D-0019): `uint8 + uint8` stays `uint8` and wraps modulo
# 256. `usize` is the pointer-width unsigned type.

def udiv(uint64 a, uint64 b) -> uint64:
    return a // b

def c21_main():
    # The maximum of each width prints as an unsigned decimal.
    print(uint8(-1))  # 255
    print(uint16(-1))  # 65535
    print(uint32(-1))  # 4294967295
    print(uint64(-1))  # 18446744073709551615

    # Same-width arithmetic is width-stable: `uint8 + uint8` stays `uint8` and
    # wraps modulo 256, so 200 + 100 == 44 (no explicit cast needed).
    uint8 a = 200
    uint8 b = 100
    print(a + b)  # 44  (width-stable: wraps modulo 256)
    print(uint8(a + b))  # 44  (the explicit cast is now redundant)

    # Unsigned comparison: 2^64-1 > 1 (a signed read would see the bits as -1).
    uint64 big = uint64(-1)
    uint64 one = 1
    print(big > one)  # True
    print(big < one)  # False

    # Unsigned division / modulo (signed -1 // 2 would be 0, -1 % 2 would be -1).
    print(big // 2)  # 9223372036854775807
    print(big % 2)  # 1
    print(udiv(big, 2))  # 9223372036854775807  (through a typed uint64 fn)

    # Logical right shift zero-fills (a signed -1 >> 60 would stay all-ones).
    print(big >> 60)  # 15  (constant count: inline lshr)
    uint64 sh = 60
    print(big >> sh)  # 15  (variable count: guarded zap_ushr)

    # Power wraps modulo 2^64.
    uint64 base = 2
    uint64 exp = 10
    print(base ** exp)  # 1024

    # Explicit reinterpret back to signed: uint64(-1) is -1 as an int64.
    print(int64(big))  # -1

    # usize is pointer-width unsigned and uses the same unsigned ops.
    usize n = 100
    print(n)  # 100
    print(n // usize(7))  # 14

    # uint8 is still the dense array dtype (image data, #49): a[i] zero-extends.
    array[uint8] buf = array[uint8]([250, 251, 252])
    print(buf[0])  # 250

# === case: width_stable_ints ===
# Golden fixture: width-stable fixed-width integer arithmetic (#1654,
# decisions/lang/1654-fixed-width-integer-semantics.md; codegen half, I#1677).
#
# Fixed-width integer arithmetic is width-stable and wraps at the operand width
# (two's-complement), superseding the promote-to-64 clause of D-0019 / #552.
# This pins the RUNTIME wrap that only the full LLVM+codegen CI job can observe
# (local LLVM is unavailable): a same-width op stays that width and wraps, a
# mixed-width op widens to the larger operand, an untyped literal adopts the
# concrete operand's width, and `int64`/`uint64` are unaffected.

def c22_main():
    # uint8 wraps modulo 256.
    uint8 u8a = 200
    uint8 u8b = 100
    print(u8a + u8b)  # 44     (300 mod 256)
    uint8 u8c = 50
    print(u8c - u8b)  # 206    (50 - 100 = -50, mod 256)
    print(u8a * u8b)  # 32     (20000 mod 256)

    # uint16 wraps modulo 65536.
    uint16 u16a = 60000
    uint16 u16b = 10000
    print(u16a + u16b)  # 4464   (70000 mod 65536)

    # uint32 wraps modulo 2^32.
    uint32 u32a = 4000000000
    uint32 u32b = 1000000000
    print(u32a + u32b)  # 705032704   (5000000000 mod 2^32)

    # int32 wraps modulo 2^32 (two's-complement signed read).
    int32 i32a = 2000000000
    int32 i32b = 2000000000
    print(i32a + i32b)  # -294967296  (4000000000 wrapped as int32)

    # An untyped literal adopts the concrete operand's width, then wraps.
    uint8 base = 250
    print(base + 10)  # 4      (260 mod 256)

    # Mixed width widens to the larger operand (no wrap when it fits).
    uint8 small = 200
    uint16 big = 500
    print(small + big)  # 700

    # int64 is unaffected at these magnitudes (no wrap).
    int64 w = 2000000000
    print(w + w)  # 4000000000

    # Power wraps at the narrow width.
    uint8 pbase = 2
    uint8 pexp = 10
    print(pbase ** pexp)  # 0      (1024 mod 256)

    # The counter idiom keeps the uint8 width and wraps on overflow.
    uint8 cnt = 255
    cnt += 1
    print(cnt)  # 0      (256 mod 256)

    # Rule 7: narrow MIN / -1 and MIN % -1 wrap two's-complement, consistent
    # with the int64 case (#742). INT32_MIN // -1 overflows int32 and wraps back
    # to INT32_MIN (the mathematical +2^31 is not representable); MIN % -1 is 0.
    int32 mn = -2147483648
    int32 neg1 = -1
    print(mn // neg1)  # -2147483648  (INT32_MIN // -1 wraps to INT32_MIN)
    print(mn % neg1)  # 0

# === case: statistics_parity_finish ===
# Golden fixture: the statistics epic finish (#1824) — Fraction/Decimal inputs
# (#1827), median_grouped / weighted means / ranked correlation / the named
# LinearRegression result (#1828), NormalDist (#1829) and kde / kde_random
# (#1830). Transcendental results use math.isclose against CPython 3.13.3 values
# (libm differs across platforms); exact Fraction/Decimal results print directly.
def c23_main():
    # --- NormalDist (#1829) ---
    auto nd = statistics.NormalDist(mu=100.0, sigma=15.0)
    if math.isclose(nd.cdf(130.0), 0.9772498680518208):
        print("nd_cdf_ok")
    if math.isclose(nd.inv_cdf(0.99), 134.8952181106126):
        print("nd_invcdf_ok")
    if math.isclose(nd.pdf(100.0), 0.02659615202676218):
        print("nd_pdf_ok")
    print("nd_zscore", nd.zscore(130.0))
    if math.isclose(nd.overlap(statistics.NormalDist(110.0, 15.0)), 0.7388826803635273):
        print("nd_overlap_ok")
    auto q = nd.quantiles(4)
    if math.isclose(q[0], 89.88265374705878) and math.isclose(q[1], 100.0) and math.isclose(q[2], 110.11734625294122):
        print("nd_quantiles_ok")
    print(nd * 2.0 + 10.0)
    print("nd_eq", nd == statistics.NormalDist(100.0, 15.0))
    print("nd_variance", nd.variance())
    auto fs = NormalDist.from_samples([2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0])
    if math.isclose(fs.mean(), 5.0):
        print("nd_from_samples_ok")
    auto smp1 = nd.samples(3, seed=42)
    auto smp2 = nd.samples(3, seed=42)
    print("nd_samples", len(smp1), smp1[0] == smp2[0])
    try:
        auto e0 = statistics.NormalDist(mu=0.0, sigma=-1.0)
        print(e0)
    except StatisticsError:
        print("nd_neg_sigma")
    try:
        print(statistics.NormalDist(0.0, 0.0).cdf(1.0))
    except StatisticsError:
        print("nd_zero_sigma_cdf")
    try:
        print(nd.inv_cdf(1.0))
    except StatisticsError:
        print("nd_invcdf_oob")

    # --- kde / kde_random (#1830): density across every kernel ---
    auto data = [-2.1, -1.3, -0.4, 1.9, 5.1, 6.2]
    if math.isclose(statistics.kde(data, h=1.5)(2.5), 0.06193585517784234):
        print("kde_normal_ok")
    if math.isclose(statistics.kde(data, 1.5, "logistic")(2.5), 0.0734509929267654):
        print("kde_logistic_ok")
    if math.isclose(statistics.kde(data, 1.5, "sigmoid")(2.5), 0.06968727577259677):
        print("kde_sigmoid_ok")
    if math.isclose(statistics.kde(data, 1.5, "rectangular")(2.5), 0.05555555555555555):
        print("kde_rectangular_ok")
    if math.isclose(statistics.kde(data, 1.5, "triangular")(2.5), 0.06666666666666665):
        print("kde_triangular_ok")
    if math.isclose(statistics.kde(data, 1.5, "parabolic")(2.5), 0.07):
        print("kde_parabolic_ok")
    if math.isclose(statistics.kde(data, 1.5, "quartic")(2.5), 0.07349999999999998):
        print("kde_quartic_ok")
    if math.isclose(statistics.kde(data, 1.5, "triweight")(2.5), 0.07202999999999998):
        print("kde_triweight_ok")
    if math.isclose(statistics.kde(data, 1.5, "cosine")(2.5), 0.07060005128215638):
        print("kde_cosine_ok")
    if math.isclose(statistics.kde(data, 1.5, "normal", cumulative=True)(2.5), 0.611738296051886):
        print("kde_cdf_normal_ok")
    if math.isclose(statistics.kde(data, 1.5, "cosine", cumulative=True)(2.5), 0.6323154376910395):
        print("kde_cdf_cosine_ok")
    auto d1 = statistics.kde_random(data, 1.5, "normal", seed=8675309)
    auto d2 = statistics.kde_random(data, 1.5, "normal", seed=8675309)
    print("kde_random_det", d1() == d2())
    list[float64] edata = []
    try:
        print(statistics.kde(edata, 1.5)(0.0))
    except StatisticsError:
        print("kde_empty")
    try:
        print(statistics.kde(data, 0.0)(0.0))
    except StatisticsError:
        print("kde_badh")
    try:
        print(statistics.kde(data, 1.5, "bogus")(0.0))
    except StatisticsError:
        print("kde_badkernel")

    # --- median_grouped / weighted means / ranked correlation / regression (#1828) ---
    if math.isclose(statistics.median_grouped([1, 2, 2, 3, 4, 4, 4, 4, 4, 5], interval=1.0), 3.7):
        print("median_grouped_ok")
    if math.isclose(statistics.fmean([85.0, 92.0, 83.0, 91.0], weights=[0.2, 0.2, 0.3, 0.3]), 87.6):
        print("fmean_weighted_ok")
    if math.isclose(statistics.harmonic_mean([40.0, 60.0], weights=[5.0, 30.0]), 56.0):
        print("hmean_weighted_ok")
    if math.isclose(statistics.correlation([1.0, 2.0, 3.0, 4.0, 5.0], [1.0, 4.0, 9.0, 16.0, 100.0], method="ranked"), 1.0):
        print("corr_ranked_ok")
    if math.isclose(statistics.correlation([1.0, 2.0, 2.0, 3.0], [10.0, 20.0, 20.0, 40.0], method="ranked"), 1.0):
        print("corr_ranked_tie_ok")
    auto fit = statistics.linear_regression([1.0, 2.0, 3.0], [2.0, 4.0, 6.0])
    print("linreg", fit.slope, fit.intercept)
    auto sl, ic = fit
    print("linreg_unpack", sl, ic)
    try:
        print(statistics.median_grouped(edata))
    except StatisticsError:
        print("mg_empty")
    try:
        print(statistics.fmean([1.0, 2.0], weights=[1.0]))
    except ValueError:
        print("fmean_wlen")
    try:
        print(statistics.harmonic_mean([1.0, -2.0], weights=[1.0, 1.0]))
    except StatisticsError:
        print("hmean_neg")
    try:
        print(statistics.correlation([1.0, 2.0], [1.0, 2.0], method="bogus"))
    except ValueError:
        print("corr_badmethod")

    # --- Fraction inputs: exact rational results (#1827) ---
    auto fr = [
        fractions.Fraction(3, 7),
        fractions.Fraction(1, 21),
        fractions.Fraction(5, 3),
        fractions.Fraction(1, 3),
    ]
    print("frac_mean", statistics.mean(fr))
    print("frac_pvar", statistics.pvariance(fr))
    print(
        "frac_var",
        statistics.variance(
            [
                fractions.Fraction(1, 6),
                fractions.Fraction(1, 2),
                fractions.Fraction(5, 3),
            ],
        ),
    )
    print("frac_median", statistics.median(fr))
    if math.isclose(statistics.stdev(fr), 0.7169263359134105):
        print("frac_stdev_ok")
    print("frac_hmean", statistics.harmonic_mean(fr))
    print(
        "frac_mode",
        statistics.mode(
            [
                fractions.Fraction(1, 2),
                fractions.Fraction(1, 2),
                fractions.Fraction(1, 3),
            ],
        ),
    )
    auto mm = statistics.multimode(
        [fractions.Fraction(1, 2), fractions.Fraction(1, 2), fractions.Fraction(1, 3)],
    )
    print("frac_mmode", len(mm), mm[0])
    list[Fraction] fempty = []
    try:
        print(statistics.mean(fempty))
    except StatisticsError:
        print("frac_mean_empty")

    # --- Decimal inputs: active-context results (#1827) ---
    auto de = [
        decimal.Decimal("0.5"),
        decimal.Decimal("0.75"),
        decimal.Decimal("0.625"),
        decimal.Decimal("0.375"),
    ]
    print("dec_mean", statistics.mean(de))
    print("dec_var", statistics.variance(de))
    print("dec_stdev", statistics.stdev(de))
    print(
        "dec_median",
        statistics.median([decimal.Decimal("1.5"), decimal.Decimal("2.5")]),
    )


def main():
    print("== case: bigint_division ==")
    c0_main()
    print("== case: bitfield_pack ==")
    c1_main()
    print("== case: decimal_module ==")
    c2_main()
    print("== case: divide_by_zero_caught ==")
    c3_main()
    print("== case: duration ==")
    c4_main()
    print("== case: float_div_zero_raises ==")
    c5_main()
    print("== case: float_format_wide ==")
    c6_main()
    print("== case: float_shortest_repr ==")
    c7_main()
    print("== case: floored_modulo ==")
    c8_main()
    print("== case: hex_codec ==")
    c9_main()
    print("== case: int32_decimal ==")
    c10_main()
    print("== case: int8_int16_scalars ==")
    c11_main()
    print("== case: int_base_bytes_print ==")
    c12_main()
    print("== case: int_pow_negative_raises ==")
    c13_main()
    print("== case: intmin_floordiv_wrap ==")
    c14_main()
    print("== case: math_fma ==")
    c15_main()
    print("== case: math_module ==")
    c16_main()
    print("== case: shift_overflow_defined ==")
    c17_main()
    print("== case: shift_valuerror_negative ==")
    c18_main()
    print("== case: statistics_module ==")
    c19_main()
    print("== case: statistics_parity_finish ==")
    c23_main()
    print("== case: unsigned_index ==")
    c20_main()
    print("== case: unsigned_ints ==")
    c21_main()
    print("== case: width_stable_ints ==")
    c22_main()
