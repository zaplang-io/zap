# Golden fixture: bigint -> float rounding (zaplang-io/zap#2503).
#
# `float64(bigint)` rounds once, to nearest with ties to even, like CPython's
# `float(int)`. The old limb loop rounded after every 32-bit limb past the
# first 64 bits, so 2**95 + 2**42 + 1 became 2**95 instead of 2**95 + 2**43.
# A value that rounds to 2**1024 or beyond raises OverflowError.

@derive(Json)
struct Reading:
    float64 value

def p2(int64 k) -> bigint:
    return bigint(2) ** bigint(k)

def check(str label, bigint value, float64 expected):
    float64 got = float64(value)
    if got == expected:
        print(label + " ok")
    else:
        print(label + " got " + str(got))

def overflow(str label, bigint value):
    try:
        float64 got = float64(value)
        print(label + " returned " + str(got))
    except OverflowError as e:
        print(label + " OverflowError: " + str(e))

def main():
    check("zero", bigint(0), 0.0)
    check("2**53", p2(53), math.ldexp(1.0, 53))
    check("2**53+1 ties to even", p2(53) + bigint(1), math.ldexp(1.0, 53))
    check("2**53+3 ties up", p2(53) + bigint(3), math.ldexp(1.0, 53) + 4.0)
    check("-(2**53+1)", bigint(0) - p2(53) - bigint(1), -math.ldexp(1.0, 53))
    check("uint64 max", p2(64) - bigint(1), math.ldexp(1.0, 64))
    check("2**64+2**11 ties to even", p2(64) + p2(11), math.ldexp(1.0, 64))
    check(
        "2**64+2**11+1 rounds up",
        p2(64) + p2(11) + bigint(1),
        math.ldexp(1.0, 64) + math.ldexp(1.0, 12),
    )
    check(
        "2**95+2**42+1 sticky",
        p2(95) + p2(42) + bigint(1),
        math.ldexp(1.0, 95) + math.ldexp(1.0, 43),
    )
    check(
        "-(2**95+2**42+1)",
        bigint(0) - p2(95) - p2(42) - bigint(1),
        -(math.ldexp(1.0, 95) + math.ldexp(1.0, 43)),
    )
    check("2**95+2**42 ties to even", p2(95) + p2(42), math.ldexp(1.0, 95))
    check(
        "2**95+2**43+2**42 ties up",
        p2(95) + p2(43) + p2(42),
        math.ldexp(1.0, 95) + math.ldexp(1.0, 44),
    )
    check("2**200+1", p2(200) + bigint(1), math.ldexp(1.0, 200))
    check("10**300", bigint(10) ** bigint(300), 1e300)
    check("largest finite", p2(1024) - p2(970) - bigint(1), 1.7976931348623157e308)
    print(float32(p2(95) + p2(42) + bigint(1)) == float32(math.ldexp(1.0, 95)))
    overflow("2**1024", p2(1024))
    overflow("rounds to 2**1024", p2(1024) - p2(970))
    overflow("-10**400", bigint(0) - bigint(10) ** bigint(400))

    auto decoded = Reading.from_json("{\"value\": 39614081257132173194818486273}")
    print(decoded.value == math.ldexp(1.0, 95) + math.ldexp(1.0, 43))
    auto dom = json.loads("-39614081257132173194818486273")
    print(dom.as_float() == -(math.ldexp(1.0, 95) + math.ldexp(1.0, 43)))
