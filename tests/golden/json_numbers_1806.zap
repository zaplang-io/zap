# Merged golden fixtures (zaplang-io/zap#1806): exact JSON numbers. Each case
# prints a `== case: <stem> ==` banner before its own output, so a golden diff
# still localizes to the exact case. Colliding top-level symbols are per-case
# prefixed `c<idx>_`.
#
# #1806 amends the D-0059 number model: the DOM integer carrier is now an
# arbitrary-precision `JsonValue.Int(bigint)` (so no integer literal ever
# silently widens to float), and `json.loads(s, parse_float="decimal")` reads a
# fraction into an exact `JsonValue.Decimal(Decimal)` instead of a lossy float64.

# === case: num_decimal_exact ===
# `parse_float="decimal"` carries a fraction as an exact base-10 Decimal, so it
# re-serializes byte-for-byte (trailing zeros and all) instead of through a
# lossy float64. Integers stay exact under the hook. The default (no hook) keeps
# the float64 carrier.
def c0_dump(str s) -> str:
    return json.dumps(json.loads(s, parse_float="decimal"))

def c0_main():
    print(c0_dump("3.14"))
    print(c0_dump("0.1"))
    print(c0_dump("100.00"))
    print(c0_dump("-2.5"))
    print(c0_dump("[0.1, 0.2]"))
    print(json.dumps(json.loads("1.5")))
    print(c0_dump("9223372036854775808"))

# === case: num_int_roundtrip ===
# No integer literal loses precision: int64 min/max, one beyond each side,
# uint64 max, and arbitrary-precision values all round-trip loads -> dumps
# byte-for-byte, nested in arrays and objects too.
def c1_dump(str s) -> str:
    return json.dumps(json.loads(s))

def c1_main():
    print(c1_dump("9223372036854775807"))
    print(c1_dump("9223372036854775808"))
    print(c1_dump("-9223372036854775808"))
    print(c1_dump("-9223372036854775809"))
    print(c1_dump("18446744073709551615"))
    print(c1_dump("123456789012345678901"))
    print(c1_dump("-123456789012345678901"))
    print(c1_dump("0"))
    print(c1_dump("-0"))
    print(c1_dump("[1, 2, 9223372036854775808]"))
    print(c1_dump("{\"id\": 18446744073709551615}"))

# === case: num_parse_float_reject ===
# An unknown `parse_float` tag raises a catchable ValueError up front. Non-finite
# constants (NaN / Infinity) are not RFC 8259 and stay a strict reject (Zap has
# no CPython-style `parse_constant` hook — a documented divergence).
def c2_main():
    auto bad_tag = False
    try:
        json.loads("1.5", parse_float="nope")
    except Exception:
        bad_tag = True
    if bad_tag:
        print("bad parse_float rejected")
    for s in ["NaN", "Infinity", "-Infinity"]:
        auto rej = False
        try:
            json.loads(s)
        except Exception:
            rej = True
        if rej:
            print("rejected " + s)

# === case: num_scan_bigint ===
# The pull scanner carries an integer token as an arbitrary-precision bigint too,
# so a value beyond int64 is not lost in a streaming parse.
def c3_main():
    for tok in json.scan("[9223372036854775808, 42]"):
        match tok:
            case JsonToken.Int(i):
                print(str(i))
            case _:
                pass

# === case: num_typed_decode ===
# Typed `@derive(Json)` decode: an int64 field round-trips an in-range value, and
# a value beyond int64 range raises a catchable ValueError (`int64(bigint)`
# overflow) instead of silently returning a wrong number.
@derive(Json)
struct c4_Rec:
    int64 id

def c4_main():
    print(c4_Rec(id=9223372036854775807).to_json())
    auto r = c4_Rec.from_json("{\"id\": -5}")
    print(r.id)
    auto overflowed = False
    try:
        auto bad = c4_Rec.from_json("{\"id\": 9223372036854775808}")
    except Exception:
        overflowed = True
    if overflowed:
        print("overflow rejected")

# === case: num_yaml_bigint ===
# `yaml.load` shares the JSON DOM, so a YAML integer beyond int64 is an exact
# bigint and re-serializes exactly through the shared `dumps`.
def c5_main():
    print(json.dumps(yaml.load("x: 123456789012345678901")))
    print(json.dumps(yaml.load("n: 9223372036854775808")))

def long_number(int64 zeros, str sign, str exp) -> str:
    return sign + "0." + "0" * zeros + "1e" + exp

@derive(Json)
struct LongJsonFloat:
    float64 n

def long_numbers_main():
    # With the sign and two exponent digits, these span both sides of 79.
    for zeros in [71, 72, 73, 74, 75]:
        for sign in ["", "-"]:
            str raw = long_number(zeros, sign, str(zeros + 1))
            assert abs(LongJsonFloat.from_json("{\"n\":" + raw + "}").n) == 1.0
            assert json.dumps(json.loads("[" + raw + "]")) == "[" + sign + "1.0]"
            for token in json.scan(raw):
                match token:
                    case JsonToken.Float(f):
                        assert abs(f) == 1.0
                    case _:
                        assert False
    str far = long_number(1500, "", "1501")
    assert json.dumps(yaml.load("n: " + far)) == "{\"n\":1.0}"
    assert json.dumps(json.loads(far)) == "1.0"
    for sign in ["", "-"]:
        str integer = sign + "1" + "0" * 1500
        assert json.dumps(json.loads(integer)) == integer
        assert json.dumps(json.loads("[" + integer + "]")) == "[" + integer + "]"
    for invalid in [far + "e", far + ".", "[" + far + ",]"]:
        bool rejected = False
        try:
            json.loads(invalid)
        except Exception:
            rejected = True
        assert rejected

@derive(Json)
struct JsonFloatFields:
    float32 narrow
    float64 wide
    list[float64] nested
    Optional[float64] maybe

def integer_float_fields_main():
    auto decoded = JsonFloatFields.from_json(
        "{\"narrow\":17,\"wide\":-9223372036854775808,\"nested\":[0,-17,9223372036854775808,0.125],\"maybe\":3}",
    )
    assert decoded.narrow == float32(17.0)
    assert decoded.wide == -9223372036854775808.0
    assert decoded.nested == [0.0, -17.0, 9223372036854775808.0, 0.125]
    assert decoded.maybe.unwrap() == 3.0
    auto fractional = JsonFloatFields.from_json(
        "{\"narrow\":-1.25,\"wide\":2.5,\"nested\":[3.5]}",
    )
    assert fractional.narrow == float32(-1.25)
    assert fractional.wide == 2.5
    assert fractional.nested == [3.5]
    assert fractional.maybe.is_none()

def main():
    print("== case: num_decimal_exact ==")
    c0_main()
    print("== case: num_int_roundtrip ==")
    c1_main()
    print("== case: num_parse_float_reject ==")
    c2_main()
    print("== case: num_scan_bigint ==")
    c3_main()
    print("== case: num_typed_decode ==")
    c4_main()
    print("== case: num_yaml_bigint ==")
    c5_main()
    long_numbers_main()
    integer_float_fields_main()
