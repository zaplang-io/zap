# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 16 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import bisect
import crypto
import decimal
import fractions
import math
import random

# === case: assert_catch ===
# Golden (epic #374, B7): a failed `assert` raises a catchable AssertionError.
# It is caught by `except AssertionError`, and — being under `Exception` in the
# hierarchy — also by `except Exception`.
def c0_main():
    try:
        assert 1 == 2
    except AssertionError as e:
        print("caught-assertion")
    try:
        assert 1 == 2
    except Exception as e:
        print("caught-exception")

# === case: assert_none_field ===
# Golden (#1184): `assert` on a nullable reference struct field compared with
# `None` compiles and runs — both while the field holds its default `None` and
# after it is assigned a struct. Previously `assert field == None` failed in
# lowering (`ZAP6001`, "Phase 1 slice") because the power-assert decomposition
# (D-0054) evaluated the bare `None` operand, which has no standalone lowering.
# `== None` / `!= None` now take the same null check as `is None` / `is not
# None` (a real `IsNull` test) and are no longer decomposed.


struct Reader:
    bytes pending


struct Client:
    Reader reader = None


def c1_main():
    auto client = Client()
    # Empty field — the default `None`.
    assert client.reader == None
    assert client.reader is None
    print("empty: reader is None")

    # After assigning a struct, the field is no longer `None`.
    client.reader = Reader(pending=b"hello")
    assert client.reader != None
    assert client.reader is not None
    print("assigned: reader is not None")

    print("done")

# === case: assert_pass ===
def c2_main():
    int64 x = 2
    assert x + 1 == 3
    assert x < 5, "x should be small"
    print("all asserts passed")

# === case: bool_list_copy ===
# Golden fixture: iterating a `list[bool]` yields `bool` loop values that append
# back into a `list[bool]`, preserving both values including `False` (#1241).
#
# A `bool` element is stored and physically read as an `i64` word (the
# `Elem::Bool` tag keeps its identity only for the Display protocol, #274), but
# the value a program OBSERVES when it iterates or indexes the list is a `bool`,
# not an integer. Before the fix the loop variable / indexed read came back
# typed `i64`, so `list[bool].append(value)` saw a mismatched element kind
# (`Elem::I64` vs `Elem::Bool`) and raised `error[ZAP6001]: append() value has
# the wrong element type` — even though the value round-trips byte-for-byte, and
# even though the identical iterate+append pattern on `list[int64]`,
# `list[float64]`, and `list[str]` worked. The read-back now narrows to the
# logical scalar type (`bool`), so it re-appends and re-stores cleanly, matching
# how string iteration already yields a `char`.
#
# Both element values — `True` AND `False` — must survive the copy, and a `bool`
# read back and printed must render `True`/`False` (not its `-1` all-ones int
# widening, cf. print_scalar_values.zap).

def copy_all[T](list[T] src) -> list[T]:
    list[T] out = []
    for value in src:
        out.append(value)
    return out

enum Attr:
    Flags(list[bool] values)
    Empty

def snapshot(Attr a) -> list[bool]:
    list[bool] out = []
    match a:
        case Attr.Flags(vs):
            for value in vs:
                out.append(value)
        case Attr.Empty:
            pass
    return out

def c3_main():
    # --- the exact issue repro: statement-`for` iterate + append ---
    list[bool] source = [True, False]
    list[bool] copied = []
    for value in source:
        copied.append(value)
    print(len(copied))  # 2
    print(copied)  # [True, False]
    print(copied[0])  # True
    print(copied[1])  # False   (False is preserved, not dropped or flipped)
    assert len(copied) == 2
    assert copied[0] == True
    assert copied[1] == False

    # --- the indexed-read sibling: `append(source[i])` ---
    list[bool] via_index = []
    via_index.append(source[1])
    via_index.append(source[0])
    print(via_index)  # [False, True]
    assert via_index[0] == False
    assert via_index[1] == True

    # --- the generic `[T]` helper over bool and the kinds that already worked:
    # the loop-variable type must round-trip for every scalar element kind ---
    list[bool] gb = copy_all([True, False, True])
    print(gb)  # [True, False, True]
    assert len(gb) == 3
    list[int64] gi = copy_all([1, 2, 3])
    print(gi)  # [1, 2, 3]
    list[str] gs = copy_all(["a", "b"])
    print(gs)  # ['a', 'b']
    list[float64] gf = copy_all([1.5, 2.5])
    print(gf)  # [1.5, 2.5]

    # --- a list[bool] extracted from an enum variant (the issue's enum case) ---
    list[bool] from_enum = snapshot(Attr.Flags([True, False, True]))
    print(from_enum)  # [True, False, True]
    assert len(from_enum) == 3
    assert from_enum[1] == False
    print(snapshot(Attr.Empty))  # []

# === case: bool_widening ===
# Golden fixture: bool widens to a wider integer by ZERO-extension (#1344). A
# `bool` is an unsigned 0/1, so `True` widens to +1, not -1. Before the fix, the
# coerce path sign-extended the i1 `True` to -1, which inverted every `bool`
# ordering comparison (`False < True` reported False). Equality was unaffected
# (both operands extend the same way, so distinct values stay distinct), so only
# the magnitude-dependent ordering is exercised here. (Explicit `bool` -> int /
# float casts are rejected by sema today — ZAP4024 — a separate gap, so they are
# not part of this fixture.)

def c4_main():
    # scalar bool ordering (Python: False < True)
    print(str(False < True))  # True
    print(str(True < False))  # False
    print(str(False <= False))  # True
    print(str(True <= True))  # True
    print(str(True > False))  # True
    print(str(False > True))  # False
    print(str(False >= True))  # False
    print(str(True >= False))  # True
    print(str(False < False))  # False
    print(str(True > True))  # False
    print("done")

# === case: fractions_module ===
# Fraction arithmetic, construction and protocols share this fixture.
# The positive cases exercise exact values and binary64 boundaries. Typed
# arithmetic errors and malformed Fraction text take separate exception paths.

def c5_parse():
    assert fractions.Fraction("\u00a0\r-1_000 \t/ 4_0\n\u3000") == fractions.Fraction(-25)
    assert fractions.Fraction("+1_2.3_4E-0_2") == fractions.Fraction(617, 5000)
    assert fractions.Fraction(".5") == fractions.Fraction(1, 2)
    assert fractions.Fraction("12.") == fractions.Fraction(12)
    assert fractions.Fraction("1e+10000") * fractions.Fraction("1e-10000") == fractions.Fraction(1)
    for text in ["", " ", ".", "+", "e1", "1e", "1e+", "1e2e3", "1e+_2", "1e18446744073709551616", "1e18446744073709551617", "1e9223372036854775808", "1e10001", "1e-10001", ".1e-10000", "1e-9223372036854775808", "_1", "1_", "1__0", "1_.2", "1._2", "1_ / 2", "1/_2", "1 2", "1/ +2", "1/ -2", "1//2", "1/2/3", "/2", "1/", "１/２"]:
        try:
            auto parsed = fractions.Fraction(text)
            assert False, "invalid Fraction text was accepted"
        except ValueError:
            pass

def c5_truth_and_hash():
    auto zero = fractions.Fraction(0, -3)
    auto half = fractions.Fraction(1, 2)
    auto large = fractions.Fraction("-18446744073709551617/3")
    auto equivalent = fractions.Fraction("-36893488147419103234/6")
    assert not bool(zero)
    assert not zero
    assert bool(half) and bool(large)
    assert not (zero and half)
    assert zero or large
    assert (1 if zero else 2) == 2
    if zero:
        assert False
    while zero:
        assert False
    if large:
        assert True
    else:
        assert False
    auto same_half = fractions.Fraction(-2, -4)
    assert half.__hash__() == same_half.__hash__()
    assert large.__hash__() == equivalent.__hash__()
    assert zero.__hash__() == fractions.Fraction(0).__hash__()
    set[Fraction] keys = {half, same_half, large, equivalent, zero}
    assert len(keys) == 3
    assert fractions.Fraction("2/4") in keys
    assert fractions.Fraction(3, 4) not in keys
    dict[Fraction, int64] values = {large: 1, half: 2, zero: 3}
    values[equivalent] = 4
    assert len(values) == 3
    assert values[large] == 4 and values[same_half] == 2 and values[fractions.Fraction(0)] == 3

struct FractionPriority:
    int64 priority
    str tag

    def __cmp__(self, FractionPriority other) -> int64:
        return self.priority - other.priority

def c5_ordering():
    auto low = fractions.Fraction(1)
    auto high = fractions.Fraction("100000000000000000001/100000000000000000000")
    auto negative = -high
    list[Fraction] xs = [high, negative, low, low]
    assert sorted(xs) == [negative, low, low, high]
    assert sorted(xs, reverse=True) == [high, low, low, negative]
    xs.sort(reverse=True)
    assert xs[0] == high and xs[3] == negative
    assert min(xs) == negative and max(xs) == high
    assert min(high, low, negative) == negative and max(low, high) == high
    auto queue = heap[Fraction](xs)
    assert queue.pop() == negative and queue.pop() == low
    assert queue.pop() == low and queue.pop() == high
    xs.sort()
    assert bisect.bisect_left(xs, low) == 1
    assert bisect.bisect_right(xs, low) == 3
    bisect.insort(xs, high)
    assert xs[3] == high and xs[4] == high
    auto one = decimal.Decimal("1.0000000000000000000")
    auto next = decimal.Decimal("1.0000000000000000001")
    auto decimals = heap[Decimal]([next, one])
    assert decimals.pop() == one
    assert bisect.bisect_right([one, next], one) == 1
    auto first = FractionPriority(1, "first")
    auto second = FractionPriority(1, "second")
    auto third = FractionPriority(2, "third")
    assert min(first, second, third).tag == "first"
    assert max(first, second).tag == "first"
    auto tagged = [third, second, first]
    tagged.sort()
    assert tagged[0].tag == "second"
    assert bisect.bisect_right(tagged, first) == 2
    auto tagged_heap = heap[FractionPriority](tagged)
    assert tagged_heap.pop().priority == 1

def c5_closest():
    assert fractions.Fraction(-1, 2).limit_denominator(1) == fractions.Fraction(-1)
    assert fractions.Fraction(-3, 2).limit_denominator(1) == fractions.Fraction(-2)
    assert fractions.Fraction(1, 2).limit_denominator(1) == fractions.Fraction(0)
    for n in range(-7, 8):
        for d in range(1, 8):
            auto target = fractions.Fraction(n, d)
            for bound in range(1, 5):
                auto best = fractions.Fraction(n // d)
                auto distance = c5_distance(best, target)
                for q in range(1, bound + 1):
                    int64 floor = n * q // d
                    for p in range(floor, floor + 2):
                        auto candidate = fractions.Fraction(p, q)
                        auto delta = c5_distance(candidate, target)
                        if delta < distance or delta == distance and (candidate.denominator() < best.denominator() or candidate.denominator() == best.denominator() and candidate < best):
                            best = candidate
                            distance = delta
                assert target.limit_denominator(bound) == best
    for cap in [0, -1]:
        try:
            auto value = fractions.Fraction(1, 2).limit_denominator(cap)
            assert False
        except ValueError:
            pass

def c5_distance(Fraction left, Fraction right) -> Fraction:
    if left < right:
        return right - left
    return left - right

def c5_float_rounding():
    auto one = fractions.Fraction(1)
    auto big = fractions.Fraction("1e400")
    assert ((big + one) / big).to_float() == 1.0
    assert fractions.Fraction(12345678901234567, 100).to_float() == 123456789012345.67
    assert fractions.Fraction("9007199254740993/9007199254740992").to_float() == 1.0
    assert fractions.Fraction("9007199254740995/9007199254740992").to_float() == 1.0000000000000004
    auto smallest = fractions.Fraction("5e-324")
    assert smallest.to_float() == 5e-324
    auto tiny = fractions.Fraction("1e-400")
    assert tiny.to_float() == 0.0
    assert math.copysign(1.0, (-tiny).to_float()) == -1.0
    assert fractions.Fraction("1.7976931348623157e308").to_float() == math.ldexp(9007199254740991.0, 971)
    for out_of_range in [big, -big, fractions.Fraction("1.7976931348623159e308")]:
        try:
            auto value = out_of_range.to_float()
            assert False
        except OverflowError:
            pass

def c5_constructors():
    auto zero = fractions.Fraction()
    auto one = fractions.Fraction(True)
    assert zero == fractions.Fraction(False)
    assert zero == fractions.Fraction(denominator=3)
    assert one == fractions.Fraction(1)
    assert fractions.Fraction(numerator="3/4", denominator=None) == fractions.Fraction(3, 4)
    auto original = fractions.Fraction("123456789012345678901234567890/7")
    assert original == fractions.Fraction(original.numerator(), original.denominator())
    assert original == fractions.Fraction(original)
    assert fractions.Fraction(100000000000000000000, 3) == fractions.Fraction("100000000000000000000/3")
    uint64 high = uint64(bigint("18446744073709551615"))
    assert fractions.Fraction(high, uint8(2)) == fractions.Fraction("18446744073709551615/2")
    assert fractions.Fraction(int8(-7), int16(2)) == fractions.Fraction(-7, 2)
    assert fractions.Fraction(int32(3), uint32(4)) == fractions.Fraction(3, 4)
    assert fractions.Fraction(usize(4), uint16(3)) == fractions.Fraction(4, 3)
    assert fractions.Fraction(int64(-7), True) == fractions.Fraction(-7)
    assert fractions.Fraction(one, fractions.Fraction(2, 3)) == fractions.Fraction(3, 2)
    assert fractions.Fraction(fractions.Fraction(2, 3), 2) == fractions.Fraction(1, 3)
    assert original.limit_denominator(bigint(10)) == original
    auto input = decimal.Decimal("-1.50")
    assert fractions.Fraction(input) == fractions.Fraction(-3, 2)
    assert fractions.from_decimal(dec=input) == fractions.Fraction(input)
    assert Fraction.from_decimal(dec=decimal.Decimal("1e40")) == fractions.Fraction("1e40")
    assert Fraction.from_float(f=0.1) == fractions.Fraction("3602879701896397/36028797018963968")
    assert fractions.from_float(f=-1.5) == fractions.Fraction(-3, 2)
    assert fractions.from_float(high) == fractions.Fraction(high)
    assert fractions.from_float(-0.0) == zero
    auto subnormal = math.ldexp(1.0, -1074)
    auto min_binary = fractions.from_float(subnormal)
    assert min_binary.to_float() == subnormal
    assert (min_binary / fractions.Fraction(2)).to_float() == 0.0
    assert (-min_binary / fractions.Fraction(2)).to_float() == 0.0
    assert math.copysign(1.0, (-min_binary / fractions.Fraction(2)).to_float()) == -1.0
    assert (min_binary * fractions.Fraction(3, 2)).to_float() == math.ldexp(2.0, -1074)
    auto max_binary = fractions.from_float(math.ldexp(9007199254740991.0, 971))
    auto overflow_midpoint = max_binary + fractions.from_float(math.ldexp(1.0, 970))
    assert (overflow_midpoint - one).to_float() == max_binary.to_float()
    try:
        auto q = overflow_midpoint.to_float()
        assert False
    except OverflowError:
        pass
    try:
        auto q = fractions.from_float(math.inf)
        assert False
    except OverflowError:
        pass
    try:
        auto q = fractions.from_decimal(decimal.Decimal("Infinity"))
        assert False
    except OverflowError:
        pass
    try:
        auto q = fractions.from_float(math.nan)
        assert False
    except ValueError:
        pass
    try:
        auto q = fractions.Fraction(decimal.Decimal("NaN"))
        assert False
    except ValueError:
        pass

def c5_numeric():
    auto a = fractions.Fraction(-7, 2)
    auto one = fractions.Fraction(1)
    auto zero = fractions.Fraction(0)
    auto third = fractions.Fraction(1, 3)
    assert a ** 2 == fractions.Fraction(49, 4)
    assert a ** (-3) == fractions.Fraction(-8, 343)
    assert zero ** 0 == one
    assert third ** bigint(3) == fractions.Fraction(1, 27)
    assert a // one == bigint(-4)
    assert a % one == fractions.Fraction(1, 2)
    assert one // a == bigint(-1)
    assert one % a == fractions.Fraction(-5, 2)
    auto quotient, remainder = divmod(a, one)
    assert quotient == bigint(-4) and remainder == fractions.Fraction(1, 2)
    assert abs(a) == -a and abs(zero) == zero and +a == a
    assert float(a) == -3.5 and float(zero) == 0.0
    assert int(a) == bigint(-3) and int(third) == bigint(0)
    assert math.floor(a) == bigint(-4) and math.ceil(a) == bigint(-3)
    assert math.trunc(a) == bigint(-3) and math.ceil(third) == bigint(1)
    assert round(a) == bigint(-4)
    assert round(fractions.Fraction(-5, 2)) == bigint(-2)
    assert round(fractions.Fraction(5, 2)) == bigint(2)
    assert round(fractions.Fraction(7, 2)) == bigint(4)
    assert round(a, 1) == a and round(third, 2) == fractions.Fraction(33, 100)
    assert round(fractions.Fraction(15), -1) == fractions.Fraction(20)
    assert round(fractions.Fraction(-25), bigint(-1)) == fractions.Fraction(-20)
    assert one.is_integer() and zero.is_integer() and not a.is_integer()
    auto n, d = a.as_integer_ratio()
    assert n == bigint(-7) and d == bigint(2)
    assert a.real() == a and a.imag() == bigint(0) and a.conjugate() == a
    auto large = fractions.Fraction("100000000000000000001/2")
    assert int(large) == bigint("50000000000000000000")
    assert math.ceil(large) == bigint("50000000000000000001")
    assert round(large) == int(large)
    assert format(large, ",.2F") == "50,000,000,000,000,000,000.50"
    assert format(a, ".2f") == "-3.50" and f"{a:.2f}" == "-3.50"
    assert format(third, "f") == "0.333333"
    assert format(third, ".1%") == "33.3%"
    assert format(fractions.Fraction(2675, 1000), ".2f") == "2.68"
    assert format(fractions.Fraction("-0.0001"), ".2f") == "-0.00"
    assert format(a, "") == "-7/2"
    try:
        auto result = zero ** (-1)
        assert False
    except ZeroDivisionError:
        pass
    try:
        auto result = a // zero
        assert False
    except ZeroDivisionError:
        pass
    try:
        auto result = a % zero
        assert False
    except ZeroDivisionError:
        pass
    try:
        auto result = divmod(a, zero)
        assert False
    except ZeroDivisionError:
        pass
    try:
        auto result = round(a, bigint("100000000000000000000"))
        assert False
    except ValueError:
        pass

def c5_main():
    c5_numeric()
    c5_constructors()
    c5_closest()
    c5_float_rounding()
    c5_ordering()
    c5_parse()
    c5_truth_and_hash()
    # --- auto-reduction to lowest terms ---
    print("reduce", str(fractions.Fraction(2, 4)), str(fractions.Fraction(100, 25)))

    # --- the exactness guarantee (the whole reason the type exists) ---
    auto third = fractions.Fraction(1, 3)
    auto sum3 = third + third + third
    print("thirds", str(sum3), str(sum3 == fractions.Fraction(1)))

    # --- sign normalization (denominator always > 0) ---
    print("sign", str(fractions.Fraction(1, -2)), str(fractions.Fraction(-3, -6)))

    # --- zero is 0/1 ---
    print(
        "zero",
        str(fractions.Fraction(0, 5)),
        str(fractions.Fraction(0, 5) == fractions.Fraction(0)),
    )

    # --- construction from int / str (ratio + decimal + scientific) ---
    print("from_int", str(fractions.Fraction(7)), str(fractions.Fraction(-8)))
    print("from_str", str(fractions.Fraction("3/4")), str(fractions.Fraction("-5/10")))
    print(
        "from_dec",
        str(fractions.Fraction("0.25")),
        str(fractions.Fraction("-0.001")),
    )
    print(
        "from_sci",
        str(fractions.Fraction("1.5e2")),
        str(fractions.Fraction("2.5E-1")),
    )

    # --- exact arithmetic ---
    auto a = fractions.Fraction(2, 3)
    auto b = fractions.Fraction(3, 4)
    print("add", str(a + b))
    print("sub", str(a - b))
    print("mul", str(a * b))
    print("div", str(a / b))

    # --- mixing with an int (promoted explicitly: no implicit promotion) ---
    print("mix_add", str(fractions.Fraction(1, 2) + fractions.Fraction(3)))
    print("mix_mul", str(fractions.Fraction(2, 5) * fractions.Fraction(10)))

    # --- comparisons: ordering + equality with an int-valued fraction ---
    print("cmp", str(a < b), str(a <= b), str(b > a), str(b >= a))
    print("eq", str(fractions.Fraction(6, 3) == fractions.Fraction(2)), str(a != b))
    assert a != None and None != a
    print("cmp_neg", str(fractions.Fraction(-1, 2) < fractions.Fraction(0, 1)))

    # --- accessors ---
    auto f = fractions.Fraction(-5, 10)
    print("accessors", str(f.numerator()), str(f.denominator()))

    # --- limit_denominator (continued-fraction convergents) ---
    auto pi = fractions.Fraction(31415926, 10000000)
    print("limden", str(pi.limit_denominator(100)), str(pi.limit_denominator(1000)))
    print("limden_kw", str(pi.limit_denominator(max_denominator=10)))
    print("limden_small", str(fractions.Fraction(3, 4).limit_denominator(100)))

    # --- float conversion (exact for 1/2, shortest round-trip for 1/3) ---
    print(
        "to_float",
        str(fractions.Fraction(1, 2).to_float()),
        str(fractions.Fraction(1, 3).to_float()),
    )

    # --- arbitrary precision (bigint numerator / denominator) ---
    print("big", str(fractions.Fraction("123456789012345678901234567890/987654321")))

    # --- a list of rationals summed exactly ---
    list[Fraction] xs = [
        fractions.Fraction(1, 2),
        fractions.Fraction(1, 3),
        fractions.Fraction(1, 6),
    ]
    Fraction total = fractions.Fraction(0)
    for x in xs:
        total = total + x
    print("list_total", str(total))
    list[Fraction] empty = []
    assert sum(xs) == total
    assert sum(empty) == fractions.Fraction(0)
    assert sum(xs, fractions.Fraction(1, 3)) == fractions.Fraction(4, 3)
    assert sum(empty, third) == third
    assert sum([], third) == third
    assert sum([fractions.Fraction(-7, 2), third]) == fractions.Fraction(-19, 6)

    # --- typed arithmetic and syntax errors ---
    try:
        auto z = fractions.Fraction(1, 0)
        print("unreached")
    except ZeroDivisionError:
        print("caught_zeroden")
    try:
        auto dz = fractions.Fraction(1, 2) / fractions.Fraction(0)
        print("unreached")
    except ArithmeticError:
        print("caught_divzero")
    try:
        auto z = fractions.Fraction("0/0")
        print("unreached")
    except ZeroDivisionError:
        print("caught_zero_ratio")
    try:
        auto bad = fractions.Fraction("1.2.3")
        print("unreached")
    except ValueError:
        print("caught_parse")
    try:
        auto bad2 = fractions.Fraction("1/-2")
        print("unreached")
    except ValueError:
        print("caught_signden")

# === case: fstrings ===
# ticket #285 (D-0026): f-string interpolation and the format mini-language.
def c6_main():
    auto n = 42
    auto x = 3.14159
    auto name = "zap"
    print(f"n={n}")
    print(f"{name} v{n}")
    print(f"{{braces}} and {n}")
    print(f"hex {n:x} oct {n:o} bin {n:b}")
    print(f"{n:02x}")
    print(f"{255:X}")
    print(f"{7:04d}")
    print(f"[{n:5}]")
    print(f"[{n:<5}]")
    print(f"[{n:^7}]")
    print(f"[{name:>6}]")
    print(f"[{name:<6}]")
    print(f"{x:.2f}")
    print(f"{x:10.3f}")
    print(f"{n:+d} {n:#x} {n:#o}")
    auto empty = f""
    print(f"[{empty}]")

# === case: iadd ===
# Golden fixture: in-place augmented assignment (ticket #61, D-0047/D-0023).
#
# `a OP= b` calls the in-place dunder `a.__iOP__(b)` when the LHS type defines
# it (mutating the operand in place, no fresh allocation), and otherwise falls
# back to deriving `a = a.__OP__(b)` from the binary operator.
#
# The two behaviours are observable through an alias: a plain `struct` is a
# reference type (D-0023), so `auto alias = a` shares identity. An in-place
# `+=`/`-=` mutates the shared instance, so the change is visible through the
# alias; the derive-from-binary fallback rebinds the local to a *new* instance,
# leaving the alias untouched.

# Defines the in-place dunders: `+=` and `-=` mutate `self` and return it.
struct Acc:
    int64 total

    def __iadd__(self, Acc other) -> Acc:
        self.total = self.total + other.total
        return self

    def __isub__(self, Acc other) -> Acc:
        self.total = self.total - other.total
        return self

# Defines only the binary `__add__`: `+=` falls back to `v = v.__add__(...)`.
struct Vec:
    int64 x

    def __add__(self, Vec other) -> Vec:
        return Vec(x=self.x + other.x)

# `@=` calls `__imatmul__` in place like every other augmented operator
# (#2646): before the shared dunder table (#2640), lowering's private in-place
# table had no `@` entry, so `@=` fell back to `__matmul__` (rebinding, alias
# untouched) and a struct with only `__imatmul__` failed to lower.
struct MatAcc:
    int64 v

    def __imatmul__(self, MatAcc other) -> MatAcc:
        self.v = self.v * other.v
        return self

    def __matmul__(self, MatAcc other) -> MatAcc:
        return MatAcc(v=-1)

# Defines only `__imatmul__`: `@=` must still lower and run.
struct MatOnly:
    int64 v

    def __imatmul__(self, MatOnly other) -> MatOnly:
        self.v = self.v + other.v
        return self

# Every augmented operator reaches its own in-place dunder: each records its
# name and mutates `self`, so the alias sees every step.
struct IpAll:
    str last
    int64 n

    def __iadd__(self, int64 k) -> IpAll:
        self.last = "__iadd__"
        self.n = self.n + k
        return self

    def __isub__(self, int64 k) -> IpAll:
        self.last = "__isub__"
        self.n = self.n + k
        return self

    def __imul__(self, int64 k) -> IpAll:
        self.last = "__imul__"
        self.n = self.n + k
        return self

    def __itruediv__(self, int64 k) -> IpAll:
        self.last = "__itruediv__"
        self.n = self.n + k
        return self

    def __ifloordiv__(self, int64 k) -> IpAll:
        self.last = "__ifloordiv__"
        self.n = self.n + k
        return self

    def __imod__(self, int64 k) -> IpAll:
        self.last = "__imod__"
        self.n = self.n + k
        return self

    def __imatmul__(self, int64 k) -> IpAll:
        self.last = "__imatmul__"
        self.n = self.n + k
        return self

    def __ipow__(self, int64 k) -> IpAll:
        self.last = "__ipow__"
        self.n = self.n + k
        return self

    def __iand__(self, int64 k) -> IpAll:
        self.last = "__iand__"
        self.n = self.n + k
        return self

    def __ior__(self, int64 k) -> IpAll:
        self.last = "__ior__"
        self.n = self.n + k
        return self

    def __ixor__(self, int64 k) -> IpAll:
        self.last = "__ixor__"
        self.n = self.n + k
        return self

    def __ilshift__(self, int64 k) -> IpAll:
        self.last = "__ilshift__"
        self.n = self.n + k
        return self

    def __irshift__(self, int64 k) -> IpAll:
        self.last = "__irshift__"
        self.n = self.n + k
        return self

def c7_main():
    auto a = Acc(total=10)
    auto alias = a  # shares identity with `a` (reference struct)
    auto b = Acc(total=5)

    a += b  # in-place: mutates the shared instance
    print(a.total)  # 15
    print(alias.total)  # 15 — the in-place effect is visible via the alias

    a -= Acc(total=3)  # in-place again
    print(a.total)  # 12
    print(alias.total)  # 12

    auto v = Vec(x=1)
    auto valias = v  # shares identity with `v`
    v += Vec(x=2)  # fallback: rebinds `v` to a fresh Vec, no mutation
    print(v.x)  # 3
    print(valias.x)  # 1 — the original instance is left unchanged

    auto m = MatAcc(v=2)
    auto malias = m
    m @= MatAcc(v=3)  # in-place __imatmul__, not __matmul__
    print(m.v)  # 6
    print(malias.v)  # 6 — mutated in place, visible via the alias

    auto mo = MatOnly(v=4)
    mo @= MatOnly(v=5)
    print(mo.v)  # 9

    auto ip = IpAll(last="", n=0)
    auto ipalias = ip
    ip += 1
    print(ipalias.last)  # __iadd__
    ip -= 2
    print(ipalias.last)  # __isub__
    ip *= 3
    print(ipalias.last)  # __imul__
    ip /= 4
    print(ipalias.last)  # __itruediv__
    ip //= 5
    print(ipalias.last)  # __ifloordiv__
    ip %= 6
    print(ipalias.last)  # __imod__
    ip @= 7
    print(ipalias.last)  # __imatmul__
    ip **= 8
    print(ipalias.last)  # __ipow__
    ip &= 9
    print(ipalias.last)  # __iand__
    ip |= 10
    print(ipalias.last)  # __ior__
    ip ^= 11
    print(ipalias.last)  # __ixor__
    ip <<= 12
    print(ipalias.last)  # __ilshift__
    ip >>= 13
    print(ipalias.last)  # __irshift__
    print(ipalias.n)  # 91

# === case: operators ===
# Golden fixture: operator overloading for user types (ticket #52, D-0047).
# A struct defines the arithmetic/equality/ordering dunders by hand; `+`, `==`,
# `!=`, `<`, `<=`, `>` desugar to those methods (the four relational operators
# derive from a single `__cmp__`, `!=` from `__eq__`). Augmented `+=` derives
# from `__add__`.
struct Vec2:
    int64 x
    int64 y

    def __add__(self, Vec2 other) -> Vec2:
        return Vec2(x=self.x + other.x, y=self.y + other.y)

    def __eq__(self, Vec2 other) -> bool:
        return self.x == other.x and self.y == other.y

    def __cmp__(self, Vec2 other) -> int64:
        if self.x < other.x:
            return -1
        if self.x > other.x:
            return 1
        if self.y < other.y:
            return -1
        if self.y > other.y:
            return 1
        return 0

def c8_main():
    auto a = Vec2(x=1, y=2)
    auto b = Vec2(x=3, y=4)
    auto c = a + b
    print(c.x)
    print(c.y)
    if a == a:
        print("a == a")
    if a != b:
        print("a != b")
    if a < b:
        print("a < b")
    if a <= a:
        print("a <= a")
    if b > a:
        print("b > a")
    # Augmented assignment derives from `__add__`.
    c += a
    print(c.x)
    print(c.y)

# === case: process_popen ===
# Golden fixture: streaming process.Popen (#976, D-0237; #2049 #2052 #2056).
# Streams are piped on request (stdin=/stdout=/stderr=process.PIPE; inherited
# otherwise).
# Incremental stdin write + read-to-EOF, a payload larger than a pipe buffer (no
# deadlock), a separate stderr stream, poll()/wait()/returncode() as
# Optional[int64], and terminate() (a signal death is -N). POSIX (streaming is
# not yet available on Windows); outputs are deterministic.
def c9_main():
    # Echo round-trip: write to stdin, signal EOF, read all of stdout.
    auto p = process.Popen(["/bin/cat"], stdin=process.PIPE, stdout=process.PIPE)
    auto n = p.write(b"hello")
    print(n)  # 5
    p.close_stdin()
    auto out = p.read_stdout_all()
    print(out)  # b'hello'
    print(p.wait())  # 0

    # 100_000 bytes of stdout — far past one pipe buffer. The netpoller-parked
    # reader drains it without deadlocking the writer.
    auto big = process.Popen(
        ["/bin/sh", "-c", "yes x | head -c 100000"],
        stdout=process.PIPE,
    )
    auto blob = big.read_stdout_all()
    print(len(blob))  # 100000
    print(big.wait())  # 0

    # Separate stderr stream (printf -> no trailing newline).
    auto es = process.Popen(["/bin/sh", "-c", "printf E 1>&2"], stderr=process.PIPE)
    auto errout = es.read_stderr_all()
    print(errout)  # b'E'
    print(es.wait())  # 0

    # poll() and returncode() are None while the child runs; both hold the
    # status once wait() reaped it.
    auto sl = process.Popen(["/bin/sleep", "1"])
    print(sl.poll().is_some())  # False
    print(sl.returncode().is_some())  # False
    print(sl.wait())  # 0
    print(sl.returncode().unwrap())  # 0
    print(sl.poll().unwrap())  # 0

    # terminate() a long sleeper: a death by SIGTERM is -15 (CPython's -N).
    auto doomed = process.Popen(["/bin/sleep", "30"])
    doomed.terminate()
    print(doomed.wait())  # -15

# === case: process_run ===
# Golden fixture: process.run spawns a subprocess and returns a
# CompletedProcess (ticket #97, #2052): args, returncode, stdout, stderr — also
# unpackable in that field order. `capture_output=True` collects the output and
# `text=True` decodes it (#2054).
def c10_main():
    auto r = process.run(
        ["/bin/echo", "hello", "world"],
        capture_output=True,
        text=True,
    )
    print(r.returncode)
    print(r.stdout)
    print(len(r.args))
    print(r.args[0])
    auto args, code, out, err = r
    print(code)
    print(len(err))

# === case: process_run_options ===
# Golden fixture: process.run options (#976, D-0237; #2054 #2055) — a replacing
# env, cwd, input=, capture toggles, and stderr->stdout merge. POSIX paths (CI
# is Linux); `printf` (no trailing newline) keeps every captured string
# single-line. `text=True` makes the output `str`.
def c11_main():
    # input= feeds stdin; cat echoes it back on stdout.
    auto a1, c1, o1, e1 = process.run(
        ["/bin/cat"],
        input="hello",
        capture_output=True,
        text=True,
    )
    print(c1)  # 0
    print(o1)  # hello
    print(len(e1))  # 0

    # env replaces the environment: the child sees ZAPX; the shell echoes it.
    auto env = {"ZAPX": "forty-two"}
    auto a2, c2, o2, e2 = process.run_shell(
        "printf %s $ZAPX",
        env=env,
        capture_output=True,
        text=True,
    )
    print(o2)  # forty-two
    print(c2)  # 0

    # cwd: run the shell's pwd in "/".
    auto a3, c3, o3, e3 = process.run_shell(
        "printf %s \"$(pwd)\"",
        cwd="/",
        capture_output=True,
        text=True,
    )
    print(o3)  # /

    # merge_stderr folds the child's stderr into stdout (err stays empty).
    auto a4, c4, o4, e4 = process.run_shell(
        "printf out; printf err 1>&2",
        merge_stderr=True,
        capture_output=True,
        text=True,
    )
    print(o4)  # outerr
    print(len(e4))  # 0

    # capture_output=False (the default): nothing is captured (both empty);
    # /bin/true produces no output, so nothing leaks to the inherited stdout.
    auto a5, c5, o5, e5 = process.run(["/bin/true"])
    print(c5)  # 0
    print(len(o5))  # 0
    print(len(e5))  # 0

# === case: random_generator ===
# Golden fixture: the NumPy-compatible bit-exact PCG64 `Generator` (#930/#931,
# D-0189). Every value here is `numpy.random.default_rng(42).<method>(...)`
# reproduced VALUE-FOR-VALUE (SeedSequence + PCG64 + Lemire integers + ziggurat /
# rejection distributions + choice/shuffle), so this fixture is the bit-exact
# contract AND a walled garden around the stream: a change that perturbs any draw
# breaks it. A fresh `default_rng(42)` per line keeps each independently checkable
# against NumPy. Integer-valued draws (integers/poisson/binomial/choice/shuffle/
# permutation) pin the engine exactly; float draws pin the ziggurat/rejection
# transforms (printed at Zap's shortest round-trip repr, == NumPy/Python repr).

def c12_main():
    # integers: buffered Lemire (32-bit for ranges <= 2^32, 64-bit above).
    auto ia = random.integers(random.default_rng(42), 0, 10, size=8)
    print("int", str(ia[0]), str(ia[1]), str(ia[2]), str(ia[7]))  # 0 7 6 6
    auto ib = random.integers(random.default_rng(42), 0, 10, size=8, endpoint=True)
    print("intend", str(ib[0]), str(ib[1]), str(ib[5]))  # 0 8 9
    auto ic = random.integers(random.default_rng(42), -5, 5, size=6)
    print("intneg", str(ic[0]), str(ic[1]), str(ic[2]))  # -5 2 1
    auto idd = random.integers(random.default_rng(42), 0, 1099511627776, size=4)
    print("intbig", str(idd[0]), str(idd[1]))  # 850973674774 482551947687
    print("intscalar", str(random.integers(random.default_rng(42), 0, 1000000)))  # 89250

    # uniform floats.
    print("random", str(random.random(random.default_rng(42))))  # 0.7739560485559633
    auto ra = random.random(random.default_rng(42), size=5)
    print("randarr", str(ra[0]), str(ra[1]), str(ra[4]))  # 0.773... 0.438... 0.094...
    print("uniform", str(random.uniform(random.default_rng(42), -3.0, 7.0)))  # 4.739560485559633
    auto ua = random.uniform(random.default_rng(42), -3.0, 7.0, size=5)
    print("uniarr", str(ua[0]), str(ua[4]))  # 4.739... -2.058...

    # normal / exponential / gamma / beta (ziggurat + rejection).
    print("stdnormal", str(random.standard_normal(random.default_rng(42))))  # 0.30471707975443135
    auto sn = random.standard_normal(random.default_rng(42), size=4)
    print("stdnarr", str(sn[0]), str(sn[1]), str(sn[3]))  # 0.304... -1.039... 0.940...
    auto nm = random.normal(random.default_rng(42), 2.0, 3.0, size=6)
    print("normal", str(nm[0]), str(nm[5]))  # 2.914... -1.906...
    print("stdexp", str(random.standard_exponential(random.default_rng(42))))  # 2.4042086039659947
    auto ex = random.exponential(random.default_rng(42), 2.5, size=4)
    print("exp", str(ex[0]), str(ex[3]))  # 6.010... 0.699...
    auto ga = random.standard_gamma(random.default_rng(42), 0.5, size=4)
    print("gammaA", str(ga[0]), str(ga[3]))  # 0.804... 0.755...
    auto gb = random.standard_gamma(random.default_rng(42), 2.5, size=4)
    print("gammaB", str(gb[0]), str(gb[3]))  # 2.646... 2.142...
    auto gc = random.gamma(random.default_rng(42), 2.5, 2.0, size=4)
    print("gammaC", str(gc[0]), str(gc[3]))  # 5.293... 4.284...
    auto ba = random.beta(random.default_rng(42), 0.5, 0.8, size=4)
    print("betaA", str(ba[0]), str(ba[3]))  # 0.626... 0.556...
    auto bb = random.beta(random.default_rng(42), 2.0, 5.0, size=4)
    print("betaB", str(bb[0]), str(bb[3]))  # 0.243... 0.298...

    # discrete: poisson (mult for lam<10, PTRS for lam>=10), binomial
    # (inversion for n*p<=30, BTPE above).
    auto p3 = random.poisson(random.default_rng(42), 3.0, size=8)
    print("pois3", str(p3[0]), str(p3[1]), str(p3[7]))  # 4 4 2
    auto p20 = random.poisson(random.default_rng(42), 20.0, size=8)
    print("pois20", str(p20[0]), str(p20[1]), str(p20[7]))  # 24 14 24
    print("poisscalar", str(random.poisson(random.default_rng(42), 5.0)))  # 8
    auto bnA = random.binomial(random.default_rng(42), 10, 0.3, size=8)
    print("binomA", str(bnA[0]), str(bnA[1]), str(bnA[7]))  # 4 3 4
    auto bnB = random.binomial(random.default_rng(42), 1000, 0.4, size=8)
    print("binomB", str(bnB[0]), str(bnB[1]), str(bnB[7]))  # 390 411 423
    auto bnC = random.binomial(random.default_rng(42), 20, 0.8, size=8)
    print("binomC", str(bnC[0]), str(bnC[7]))  # 15 15

    # choice over an int population: replace / no-replace (Floyd) / p=.
    auto chA = random.choice(random.default_rng(42), 8, size=6)
    print("choiceA", str(chA[0]), str(chA[1]), str(chA[5]))  # 0 6 6
    auto chB = random.choice(random.default_rng(42), 10, size=4, replace=False)
    print("choiceB", str(chB[0]), str(chB[1]), str(chB[3]))  # 4 0 6
    auto chC = random.choice(
        random.default_rng(42),
        5,
        size=8,
        p=array[f64]([0.1, 0.2, 0.3, 0.25, 0.15]),
    )
    print("choiceC", str(chC[0]), str(chC[1]), str(chC[7]))  # 3 2 3
    print("choiceScalar", str(random.choice(random.default_rng(42), 100)))  # 8

    auto explicit_default = random.default_rng(42)
    auto implicit_default = random.default_rng(42)
    float64 no_size = random.normal(explicit_default, size=None)
    int64 no_weights = random.choice(explicit_default, 100, p=None, size=None)
    auto no_weights_array = random.choice(explicit_default, 100, size=(2, 2), p=None)
    float64 baseline = random.normal(implicit_default)
    int64 baseline_choice = random.choice(implicit_default, 100)
    auto baseline_array = random.choice(implicit_default, 100, size=(2, 2))
    auto entropy = random.random(random.default_rng(seed=None))
    bool same_array = no_weights_array[0, 0] == baseline_array[0, 0] and no_weights_array[0, 1] == baseline_array[0, 1] and no_weights_array[1, 0] == baseline_array[1, 0] and no_weights_array[1, 1] == baseline_array[1, 1]
    print(
        "rng None defaults",
        no_size == baseline,
        no_weights == baseline_choice,
        same_array,
        entropy >= 0.0 and entropy < 1.0,
    )

    # shuffle (in place) / permutation (int -> shuffled arange). Both are the
    # same random_interval Fisher-Yates over arange(10), so both give 5 6 ... 8.
    auto sh = array[i64]([0, 1, 2, 3, 4, 5, 6, 7, 8, 9])
    random.shuffle(random.default_rng(42), sh)
    print("shuffle", str(sh[0]), str(sh[1]), str(sh[9]))  # 5 6 8
    auto pm = random.permutation(random.default_rng(42), 10)
    print("perm", str(pm[0]), str(pm[1]), str(pm[9]))  # 5 6 8

    # N-D size: a 2x3 array of standard normals (row-major sequential draws).
    auto nd = random.normal(random.default_rng(42), 0.0, 1.0, size=(2, 3))
    print(
        "ndsize",
        str(nd.ndim),
        str(nd.shape[0]),
        str(nd.shape[1]),
        str(nd[0, 0]),
        str(nd[1, 2]),
    )  # 2 2 3 0.304... -1.302...

# === case: random_module ===
# Golden fixture: the `random` stdlib module (ticket #98, D-0056). A seedable
# xoshiro256** generator. Seeding makes every draw deterministic, so this golden
# is reproducible across platforms and both collectors. The first line locks the
# exact generator output (a seeded sum of randint draws); the rest assert the
# structural invariants (ranges, choice membership, shuffle preserves the
# multiset, same seed -> same draw).

value struct RandomLeaf:
    int64 n

value struct RandomValue:
    RandomLeaf leaf

struct RandomRef:
    int64 n

def check_choice_value_semantics():
    list[RandomValue] values = [RandomValue(RandomLeaf(1))]
    auto a = random.choice(values)
    auto b = crypto.choice(values)
    a.leaf.n = 2
    b.leaf.n = 3
    assert a.leaf.n == 2
    assert b.leaf.n == 3
    assert values[0].leaf.n == 1

    list[RandomRef] refs = [RandomRef(4)]
    auto x = random.choice(refs)
    auto y = crypto.choice(refs)
    x.n = 5
    assert y.n == 5
    y.n = 6
    assert refs[0].n == 6

    list[bool] flags = [True]
    bool f = random.choice(flags)
    bool g = crypto.choice(flags)
    assert f and g

    list[list[int64]] nested = [[8]]
    auto row = random.choice(nested)
    row.append(9)
    assert len(crypto.choice(nested)) == 2

def check_random_integers():
    assert random.randrange(1) == 0
    assert random.randrange(start=6, stop=8, step=4) == 6
    assert random.randrange(step=-7, stop=0, start=5) == 5
    int64 lo = -9223372036854775807 - 1
    int64 hi = 9223372036854775807
    assert random.randrange(lo, hi) < hi
    int64 spaced = random.randrange(hi, lo, lo)
    assert spaced == hi or spaced == -1
    assert random.getrandbits(0) == bigint(0)
    assert random.getrandbits(1) <= bigint(1)
    bigint many = random.getrandbits(130)
    assert many >= bigint(0) and many < bigint(1361129467683753853853498429727072845824)
    assert len(random.randbytes(0)) == 0
    random.seed(5)
    bytes buf = random.randbytes(n=17)
    random.seed(5)
    assert len(buf) == 17
    assert random.randbytes(17) == buf
    try:
        random.randrange(0)
        assert False
    except ValueError:
        pass
    try:
        random.randrange(0, 3, 0)
        assert False
    except ValueError:
        pass
    try:
        random.randrange(0, None, 2)
        assert False
    except TypeError:
        pass
    try:
        random.getrandbits(-1)
        assert False
    except ValueError:
        pass
    try:
        random.randbytes(-1)
        assert False
    except ValueError:
        pass

def check_random_sequences():
    str bmp = random.choice(seq="é")
    assert bmp == "é"
    assert random.choice("🦎") == "🦎"
    assert random.choice(b"\xff") == 255
    assert random.choice(bytearray(b"\x00")) == 0
    assert random.choice((23,)) == 23
    int64 selected = random.choice((3, 6, 9))
    assert selected == 3 or selected == 6 or selected == 9
    tuple[int64] xs = tuple([4])
    assert random.choice(xs) == 4
    assert random.choice(range(8, 3, -5)) == 8
    auto p = random.choice((RandomValue(RandomLeaf(2)),))
    p.leaf.n = 3
    assert p.leaf.n == 3
    try:
        random.choice("")
        assert False
    except IndexError:
        pass
    try:
        random.choice(b"")
        assert False
    except IndexError:
        pass
    try:
        random.choice(range(0))
        assert False
    except IndexError:
        pass
    try:
        random.choice(())
        assert False
    except IndexError:
        pass

struct RandomPopulation:
    list[int64] items
    int64 lengths
    int64 reads

    def __len__(self) -> int64:
        self.lengths += 1
        return len(self.items)

    def __getitem__(self, int64 index) -> int64:
        self.reads += 1
        return self.items[index]

def check_random_sequence_sampling():
    list[str] text = random.sample("é🦎", 2)
    assert len(text) == 2 and text[0] != text[1]
    assert (text[0] == "é" or text[0] == "🦎") and (text[1] == "é" or text[1] == "🦎")
    assert random.choices("é🦎", weights=[0, 2], k=2) == ["🦎", "🦎"]
    assert random.sample(b"\xff", 1, counts=[2]) == [255]
    assert random.choices(bytearray(b"\x00"), k=2) == [0, 0]
    assert random.choices((4, 7), cum_weights=[0, 5], k=2) == [7, 7]
    tuple[int64] fixed = tuple([9])
    assert random.sample(fixed, 1) == [9]
    auto queue = deque[int64]()
    queue.append(13)
    assert random.sample(queue, 1) == [13]
    assert random.choices(array[int64]([15]), k=2) == [15, 15]
    assert random.sample(range(10, 0, -10), 1) == [10]
    auto huge = random.sample(range(0, 1000000000000, 2), k=4)
    for item in huge:
        assert 0 <= item and item < 1000000000000 and item % 2 == 0
    assert len(set(huge)) == 4
    auto seq = RandomPopulation([17], 0, 0)
    assert random.sample(seq, 1) == [17]
    assert random.Random(4).choices(seq, k=2) == [17, 17]
    assert seq.lengths == 2 and seq.reads == 3

    auto empty = ()
    assert len(random.sample(empty, 0)) == 0
    assert len(random.choices(empty, k=0)) == 0
    try:
        random.choice(empty)
        assert False
    except IndexError:
        pass
    try:
        random.choices(empty)
        assert False
    except IndexError:
        pass

def check_random_sampling():
    list[int64] xs = [2, 5, 11]
    list[int64] picked = random.sample(xs, 3)
    assert len(picked) == 3
    assert picked[0] + picked[1] + picked[2] == 18
    assert picked[0] != picked[1] and picked[1] != picked[2] and picked[0] != picked[2]
    assert xs[0] == 2 and xs[1] == 5 and xs[2] == 11
    list[str] votes = random.sample(population=["a", "b", "c"], k=5, counts=[2, 0, 3])
    int64 count = 0
    for vote in votes:
        assert vote != "b"
        if vote == "a":
            count += 1
    assert count == 2
    list[int64] weighted = random.choices(xs, [0.0, 1.0, 0.0], k=12)
    for choice in weighted:
        assert choice == 5
    list[int64] cumulative = random.choices(xs, cum_weights=[0, 0, 5])
    assert cumulative[0] == 11
    list[int64] empty = []
    assert len(random.choices(empty, k=-3)) == 0
    assert len(random.sample(empty, 0)) == 0

    list[RandomValue] values = [RandomValue(RandomLeaf(1))]
    auto copies = random.choices(values, k=2)
    copies[0].leaf.n = 5
    assert copies[0].leaf.n == 5
    assert values[0].leaf.n == 1 and copies[1].leaf.n == 1
    auto value_sample = random.sample(values, 2, counts=[2])
    value_sample[0].leaf.n = 9
    assert value_sample[0].leaf.n == 9
    assert values[0].leaf.n == 1 and value_sample[1].leaf.n == 1
    auto ref = RandomRef(9)
    auto refs = random.sample([ref], 1)
    assert refs[0] is ref

    try:
        random.sample(xs, 4)
        assert False
    except ValueError:
        pass
    try:
        random.sample(xs, -1)
        assert False
    except ValueError:
        pass
    try:
        random.sample(xs, 1, counts=[1, -1, 1])
        assert False
    except ValueError:
        pass
    try:
        random.choices(empty)
        assert False
    except IndexError:
        pass
    try:
        random.choices(xs, weights=[1.0])
        assert False
    except ValueError:
        pass
    try:
        random.choices(xs, weights=[0, 0, 0])
        assert False
    except ValueError:
        pass
    try:
        random.choices(xs, cum_weights=[1, 0, 2])
        assert False
    except ValueError:
        pass

def check_random_distributions():
    assert random.triangular(high=7, low=7, mode=None) == 7.0
    random.seed(42)
    for _ in range(16):
        float64 wide_uniform = random.uniform(-1e308, 1e308)
        float64 wide_triangular = random.triangular(1e308, -1e308, mode=-9e307)
        assert -1e308 <= wide_uniform and wide_uniform <= 1e308
        assert -1e308 <= wide_triangular and wide_triangular <= 1e308
    assert random.gauss(mu=6, sigma=0) == 6.0
    assert random.normalvariate(sigma=0) == 0.0
    assert random.lognormvariate(0, 0) == 1.0
    assert random.expovariate(lambd=-2) <= 0.0
    assert random.paretovariate(3) >= 1.0
    assert random.weibullvariate(2, 3) >= 0.0
    assert random.binomialvariate(n=7, p=1) == 7
    assert random.binomialvariate(7, 0) == 0
    random.seed(3)
    auto saved = random.getstate()
    float64 g = random.gauss()
    float64 b = random.betavariate(0.5, 2)
    random.setstate(saved)
    assert random.gauss() == g
    assert random.betavariate(0.5, 2) == b
    for _ in range(20):
        float64 t = random.triangular(3, -1, mode=0)
        float64 v = random.vonmisesvariate(-1, 0.9)
        assert -1.0 <= t and t <= 3.0
        assert 0.0 <= v and v < 6.283185307179587
        assert random.gammavariate(2, 0.5) > 0.0
    try:
        random.expovariate(0)
        assert False
    except ZeroDivisionError:
        pass
    try:
        random.paretovariate(0)
        assert False
    except ZeroDivisionError:
        pass
    auto weibull_rng = random.Random(2)
    auto weibull_state = weibull_rng.getstate()
    while weibull_rng.random() <= 0.75:
        weibull_state = weibull_rng.getstate()
    weibull_rng.setstate(weibull_state)
    try:
        weibull_rng.weibullvariate(1.0, 1e-6)
        assert False
    except OverflowError:
        pass
    weibull_rng.setstate(weibull_state)
    assert weibull_rng.weibullvariate(1.0, -1e-6) == 0.0
    random.setstate(weibull_state)
    try:
        random.weibullvariate(1.0, 1e-6)
        assert False
    except OverflowError:
        pass
    try:
        random.weibullvariate(1, 0)
        assert False
    except ZeroDivisionError:
        pass
    try:
        random.gammavariate(0, 2)
        assert False
    except ValueError:
        pass
    try:
        random.betavariate(2, -1)
        assert False
    except ValueError:
        pass
    try:
        random.binomialvariate(n=-1)
        assert False
    except ValueError:
        pass
    try:
        random.binomialvariate(p=1.1)
        assert False
    except ValueError:
        pass

def check_random_instances():
    random.seed(16)
    float64 module_first = random.random()
    random.seed(16)
    auto a = random.Random(seed=78)
    auto b = random.Random(78)
    assert a is not b
    assert a.randint(a=0, b=99) == b.randint(0, 99)
    assert a.gauss(sigma=2) == b.gauss(sigma=2)
    assert a.choice(seq="x") == "x"
    assert len(a.sample(population=[1, 2], k=2)) == 2
    assert b.choices([8], k=2)[1] == 8
    assert b.randrange(1) == 0
    assert len(a.randbytes(n=9)) == 9
    assert random.random() == module_first

    auto snapshot = a.getstate()
    bigint expected = a.getrandbits(100)
    b.setstate(state=snapshot)
    assert b.getrandbits(100) == expected
    a.setstate(snapshot)
    assert a.getrandbits(100) == expected
    a.seed(-77)
    b.seed(77)
    assert a.random() == b.random()
    assert random.Random(9).uniform(b=4, a=4) == 4.0

    auto os_rng = random.SystemRandom()
    os_rng.seed()
    os_rng.seed(a="ignored")
    assert os_rng.choice(seq=(9,)) == 9
    assert os_rng.choice(b"\xff") == 255
    assert len(os_rng.randbytes(n=40)) == 40
    assert os_rng.randint(a=10, b=10) == 10
    assert os_rng.getrandbits(0) == bigint(0)
    float64 draw = os_rng.random()
    assert draw >= 0.0 and draw < 1.0
    assert os_rng.binomialvariate(6, 1.0) == 6
    auto values = [4, 5, 6]
    os_rng.shuffle(x=values)
    assert values[0] + values[1] + values[2] == 15
    try:
        os_rng.getstate()
        assert False
    except RuntimeError:
        pass
    try:
        os_rng.setstate(state=snapshot)
        assert False
    except RuntimeError:
        pass

def random_keyword_operand(list[int64] calls, int64 id) -> float64:
    calls.append(id)
    return 6.0

def c13_main():
    # Exact generator output: sum of five randint(1, 6) draws from seed 12345.
    random.seed(12345)
    int64 total = 0
    for i in range(0, 5):
        total = total + random.randint(1, 6)
    print(total)

    # random() is in [0, 1), so its integer part is always 0.
    print(int64(random.random()))

    # uniform(a, b) stays within [a, b).
    float64 u = random.uniform(10.0, 20.0)
    if u >= 10.0 and u < 20.0:
        print(1)
    else:
        print(0)

    # choice returns a member of the sequence.
    auto xs = [100, 200, 300]
    int64 c = random.choice(xs)
    if c == 100 or c == 200 or c == 300:
        print(1)
    else:
        print(0)

    # shuffle permutes in place, preserving the multiset (sum is invariant).
    auto ys = [1, 2, 3, 4, 5]
    random.shuffle(ys)
    int64 s = 0
    for y in ys:
        s = s + y
    print(s)

    # Determinism: the same seed yields the same first draw.
    random.seed(999)
    int64 a = random.randint(0, 1000000)
    random.seed(999)
    int64 b = random.randint(0, 1000000)
    if a == b:
        print(1)
    else:
        print(0)

    list[int64] call_order = []
    assert random.uniform(b=random_keyword_operand(call_order, 2), a=random_keyword_operand(call_order, 1)) == 6.0
    assert call_order[0] == 2 and call_order[1] == 1
    assert random.uniform(b=7, a=7) == 7.0
    assert random.uniform(7, b=7) == 7.0
    assert random.randint(b=8, a=8) == 8
    assert random.choice(seq=[8]) == 8
    auto one = [8]
    random.shuffle(x=one)
    assert one[0] == 8
    random.seed(a=43)
    float64 alias_seed = random.random()
    random.seed(n=43)
    assert random.random() == alias_seed
    auto np = random.default_rng(seed=42)
    assert random.normal(np, scale=0.0, loc=9.0) == 9.0
    auto shape = (2, 3)
    auto fills = random.normal(np, size=shape, scale=0.0, loc=7.0)
    assert fills[1, 2] == 7.0

    random.seed(95)
    auto saved = random.getstate()
    float64 before = random.random()
    int64 after = random.randint(0, 99)
    random.setstate(state=saved)
    assert random.random() == before
    assert random.randint(0, 99) == after
    random.setstate(saved)
    assert random.random() == before

    random.seed(-95)
    assert random.random() == before
    random.seed(95.0)
    assert random.random() == before
    random.seed(-9223372036854775807 - 1)
    float64 min_seed = random.random()
    random.seed(9223372036854775808)
    assert random.random() == min_seed

    random.seed(100000000000000000000)
    float64 big_seed = random.random()
    random.seed(-100000000000000000000)
    assert random.random() == big_seed

    random.seed("é")
    float64 buf_seed = random.random()
    random.seed(b"\xc3\xa9")
    assert random.random() == buf_seed
    random.seed(bytearray(b"\xc3\xa9"))
    assert random.random() == buf_seed

    random.seed(1.25)
    float64 frac_seed = random.random()
    random.seed(1.25)
    assert random.random() == frac_seed
    random.seed()
    random.seed(None)

    check_choice_value_semantics()
    check_random_integers()
    check_random_sequences()
    check_random_sampling()
    check_random_sequence_sampling()
    check_random_distributions()
    check_random_instances()

    int64 lo = -9223372036854775807 - 1
    int64 hi = 9223372036854775807
    assert random.randint(lo, lo) == lo
    assert random.randint(hi, hi) == hi
    assert random.randint(-1, hi) >= -1
    random.seed(42)
    int64 whole = random.randint(lo, hi)
    random.seed(42)
    assert random.randint(lo, hi) == whole

# === case: regex_global ===
# Golden fixture: global regex match `=~ m/.../g` yields an *iterable* of match
# objects (#1078, D-0010 — Python `re.finditer` semantics). Exercises ordered,
# non-overlapping matches, an empty iteration when nothing matches, zero-length
# matches making forward progress on both ASCII and multibyte UTF-8 input, and
# numbered + named capture access on each yielded match. The single-match form
# and `s///g` substitution stay covered by regex.zap (unchanged).
def c14_main():
    # Ordered, non-overlapping matches; `group(0)` is each whole match.
    for mt in "abc def" =~ m/[a-z]+/g:
        print(mt.group(0))

    print("--")

    # No match: the loop body never runs (empty iteration).
    auto n = 0
    for mt in "xyz" =~ m/[0-9]+/g:
        n = n + 1
    print(n)

    print("--")

    # Zero-length matches (ASCII): `a*` on "xay" — the empty matches make
    # forward progress (advance one code point) so the iterator terminates.
    # re.finditer yields 4 spans: (0,0) (1,2) (2,2) (3,3).
    auto c = 0
    for mt in "xay" =~ m/a*/g:
        c = c + 1
    print(c)

    print("--")

    # Zero-length matches on multibyte UTF-8: "é" is two bytes, so progress must
    # advance by a full code point, not one byte. Code-point count matches
    # CPython's `re.finditer('a*', 'éa')` -> 3 spans.
    auto u = 0
    for mt in "éa" =~ m/a*/g:
        u = u + 1
    print(u)

    print("--")

    # Numbered capture groups are accessible on each yielded match.
    for mt in "a1 b2" =~ m/([a-z])([0-9])/g:
        auto g1 = mt.group(1)
        auto g2 = mt.group(2)
        print(g1)
        print(g2)

    print("--")

    # Named capture groups are accessible on each yielded match.
    for mt in "x=1;y=2" =~ m/(?<k>[a-z])=(?<v>[0-9])/g:
        auto k = mt.group("k")
        auto v = mt.group("v")
        print(k)
        print(v)

# === case: scoped_field_drop_glue_unwind ===
# Golden (#876, D-0159): the `@scoped` drop-glue runs on the EXCEPTION-UNWIND exit
# path too, not just normal fall-through. An exception raised inside the composite
# `with` body unwinds out; the owner's `__exit__` runs, then the owned fields'
# `__exit__` in reverse declaration order, then the exception propagates to the
# caller's handler ("after" is never printed).
@scoped
struct Res:
    int64 id = 0
    def __enter__(self) -> Res:
        return self
    def __exit__(self):
        print(self.id)

@scoped
struct Pair:
    Res a
    Res b
    def __enter__(self) -> Pair:
        self.a = Res(1)
        self.b = Res(2)
        return self
    def __exit__(self):
        print("exit pair")

def risky():
    with Pair() as p:
        print("before")
        raise "boom"
        print("after")

def c15_main():
    try:
        risky()
    except Exception as e:
        print("caught")

def main():
    print("== case: assert_catch ==")
    c0_main()
    print("== case: assert_none_field ==")
    c1_main()
    print("== case: assert_pass ==")
    c2_main()
    print("== case: bool_list_copy ==")
    c3_main()
    print("== case: bool_widening ==")
    c4_main()
    print("== case: fractions_module ==")
    c5_main()
    print("== case: fstrings ==")
    c6_main()
    print("== case: iadd ==")
    c7_main()
    print("== case: operators ==")
    c8_main()
    print("== case: process_popen ==")
    c9_main()
    print("== case: process_run ==")
    c10_main()
    print("== case: process_run_options ==")
    c11_main()
    print("== case: random_generator ==")
    c12_main()
    print("== case: random_module ==")
    c13_main()
    print("== case: regex_global ==")
    c14_main()
    print("== case: scoped_field_drop_glue_unwind ==")
    c15_main()
