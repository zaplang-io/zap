# Golden fixture: bigint <-> unsigned-integer conversion above int64 range
# (zaplang-io/zap#2283). 5 cases in one compile+link+run cycle (merged-fixture
# convention #2206). Banner `== case: <stem> ==` localizes a diff.
#
# Two defects this fixture walls off:
#
#   1. `bigint(u)` for an unsigned source above int64 range used to coerce the
#      value to a signed `int64` first, so `bigint(uint64 max)` built the wrong
#      magnitude (-1). It must zero-extend the unsigned source and keep the true
#      value (`zap_bigint_from_u64`).
#   2. `uint64(b)` routed through the signed `zap_bigint_to_i64`, which RAISES
#      for any value `> INT64_MAX`, so a `uint64` that could hold the value was
#      unreachable. It must take the low-64-bit value for a bigint in
#      `[0, 2^64)` (`zap_bigint_to_u64`).
#
# Documented semantics (decisions/lang/2283-bigint-unsigned-conversion.md):
# bigint -> fixed-width conversions are RANGE-CHECKED (not modular-wrapping),
# in both sign directions, matching the existing signed `int64(bigint)`: a
# negative bigint or one `>= 2^64` raises a catchable `OverflowError` when
# converted to an unsigned target. Narrowing to a width smaller than uint64 then
# modular-truncates the (confirmed in-range) uint64 value, matching the
# fixed-width `uintN(uint64)` reinterpret semantics (#552).

def c0_from_unsigned():
    # bigint(u) zero-extends an unsigned source: the TRUE magnitude is kept,
    # never reinterpreted as a signed int64 (the #2283 bug gave -1 for uint64
    # max). Every unsigned width + the int64 boundary + uint64 max.
    print(bigint(uint8(255)))
    print(bigint(uint16(65535)))
    print(bigint(uint32(4294967295)))
    uint64 zero = 0
    print(bigint(zero))
    uint64 imax = 9223372036854775807  # int64 max
    print(bigint(imax))
    # A literal above int64 range is typed `bigint`, so build the above-int64
    # uint64 values through uint64 arithmetic (no bigint->uint64 literal assign).
    uint64 imaxp1 = uint64(9223372036854775807) + uint64(1)  # int64 max + 1 (was built as -1)
    print(bigint(imaxp1))
    uint64 umax = uint64(0) - uint64(1)  # uint64 max (was built as -1)
    print(bigint(umax))

def c1_neg_overflow():
    # A negative bigint is out of every unsigned range: converting it to an
    # unsigned target raises a catchable OverflowError (range-checked, not a
    # two's-complement reinterpret), consistent with the signed `int64(bigint)`
    # overflow raise.
    try:
        auto x = uint64(bigint("-1"))
        print(x)
    except OverflowError:
        print("neg_to_uint64_raises")
    try:
        auto y = uint8(bigint("-5"))
        print(y)
    except OverflowError:
        print("neg_to_narrow_raises")
    # OverflowError is a subclass of ArithmeticError (CPython parity), so a
    # broader handler still catches it.
    try:
        auto z = uint64(bigint("-42"))
        print(z)
    except ArithmeticError:
        print("neg_caught_as_arith")

def c2_roundtrip():
    # uint64 -> bigint -> str, and bigint(str) -> uint64, both directions, for
    # a value above int64 range and a mid-range value.
    uint64 big = uint64(0) - uint64(1)  # uint64 max (built via uint64 arithmetic)
    print(str(bigint(big)))
    uint64 back = uint64(bigint("18446744073709551615"))
    print(back)
    # 1234567890 * 1e10 + 1234567890 == 12345678901234567890 (< 2^64, no wrap)
    uint64 mid = uint64(1234567890) * uint64(10000000000) + uint64(1234567890)
    print(bigint(mid))
    print(uint64(bigint("12345678901234567890")))
    uint32 u32 = 4294967295
    print(uint32(bigint(u32)))

def c3_to_narrow():
    # bigint -> a width smaller than uint64 modular-truncates the (in-range)
    # value, matching `uintN(uint64)` (#552). CPython parity: these equal
    # `int(...) & mask`.
    print(uint8(bigint("300")))  # 300 & 0xff = 44
    print(uint8(bigint("255")))  # 255
    print(uint16(bigint("70000")))  # 70000 & 0xffff = 4464
    print(uint32(bigint("4294967296")))  # 2**32 & 0xffffffff = 0
    print(uint32(bigint("5000000000")))  # 5000000000 & 0xffffffff = 705032704

def c4_to_uint64():
    # uint64(bigint) across the int64 boundary; a bigint >= 2^64 is out of
    # uint64 range and raises a catchable OverflowError.
    print(uint64(bigint("0")))
    print(uint64(bigint("9223372036854775807")))  # int64 max
    print(uint64(bigint("9223372036854775808")))  # int64 max + 1 (was: raised)
    print(uint64(bigint("18446744073709551615")))  # uint64 max (was: raised)
    try:
        auto over = uint64(bigint("18446744073709551616"))  # 2**64
        print(over)
    except OverflowError:
        print("u64_overflow_raises")

def main():
    print("== case: bigint_u_from_unsigned ==")
    c0_from_unsigned()
    print("== case: bigint_u_neg_overflow ==")
    c1_neg_overflow()
    print("== case: bigint_u_roundtrip ==")
    c2_roundtrip()
    print("== case: bigint_u_to_narrow ==")
    c3_to_narrow()
    print("== case: bigint_u_to_uint64 ==")
    c4_to_uint64()
