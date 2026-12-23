# Mixed key representations still compare by membership (#2590).

enum Switch:
    OFF
    ON

def set_comparisons():
    set[int64] ints = {1, -2, 0}
    set[float64] floats = {-0.0, 1.0, -2.0}
    set[float64] more = {1.0, -2.0, 0.0, 0.5}
    set[str] strings = {"1", "-2", "0"}
    set[int64] empty_ints = set[int64]()
    set[float64] empty_floats = set[float64]()
    set[str] empty_strings = set[str]()

    assert ints == floats and floats == ints
    assert not floats != ints
    assert ints != more and more != ints
    assert ints <= floats and ints >= floats
    assert not (ints < floats or ints > floats)
    assert ints < more and more > ints
    assert not (more <= ints or ints >= more)
    assert ints != strings and strings != ints
    assert not (ints <= strings or strings >= ints)
    assert not (strings <= ints or ints >= strings)
    assert empty_ints == empty_floats and empty_ints == empty_strings
    assert empty_strings != ints and ints != empty_strings
    assert empty_strings < ints and ints > empty_strings
    assert empty_ints <= empty_strings and empty_strings >= empty_ints
    assert not empty_strings > empty_ints

def word_keys():
    set[bool] zero_one = {True, False}
    set[int64] ints = {0, 1}
    set[int64] two = {2}
    set[float64] floats = {1.0, -0.0}
    set[float64] fractional = {0.5}
    set[char] letters = {"a"[0]}
    set[int64] codepoints = {97}
    set[float64] float_codepoints = {97.0}
    set[Switch] switches = {Switch.ON}
    set[float64] on = {1.0}
    dict[bool, str] bool_keys = {True: "yes", False: "no"}
    dict[float64, str] float_keys = {1.0: "yes", 0.0: "no"}

    assert zero_one == ints and ints == zero_one
    assert zero_one == floats and floats == zero_one
    assert not (two <= zero_one or fractional <= zero_one)
    assert letters == codepoints and codepoints == letters
    assert letters == float_codepoints and float_codepoints == letters
    assert switches == on and on == switches
    assert bool_keys == float_keys and float_keys == bool_keys

def numeric_boundaries():
    set[int64] one = {1}
    set[float64] fraction = {1.5}
    set[float64] subnormal = {5e-324}
    set[int64] zero = {0}
    set[int64] rounded = {9007199254740993}
    set[int64] exact = {9007199254740992}
    set[float64] nearby = {9007199254740992.0}
    set[int64] lowest = {-9223372036854775807 - 1}
    set[float64] lowest_float = {-9223372036854775808.0}
    set[int64] highest = {9223372036854775807}
    set[float64] out_of_range = {9223372036854775808.0}
    set[float64] below_range = {-9223372036854777856.0}
    set[float64] infinite = {1e308 * 2.0, -1e308 * 2.0, 0.0}

    assert one != fraction and fraction != one
    assert zero != subnormal and subnormal != zero
    assert rounded != nearby and nearby != rounded
    assert not (rounded <= nearby or nearby <= rounded)
    assert exact == nearby and nearby == exact
    assert lowest == lowest_float and lowest_float == lowest
    assert highest != out_of_range and out_of_range != highest
    assert lowest != below_range and below_range != lowest
    assert zero < infinite
    assert not infinite <= zero

def dict_comparisons():
    dict[int64, list[int64]] ints = {1: [10], 0: [20]}
    dict[float64, list[int64]] floats = {-0.0: [20], 1.0: [10]}
    dict[float64, list[int64]] changed = {1.0: [20], 0.0: [10]}
    dict[float64, list[int64]] missing = {1.5: [10], 0.0: [20]}
    dict[str, list[int64]] strings = {"1": [10], "0": [20]}
    dict[int64, int64] empty_ints = {}
    dict[float64, int64] empty_floats = {}
    dict[str, int64] empty_strings = {}
    dict[int64, int64] rounded = {9007199254740993: 1}
    dict[float64, float64] nearby = {9007199254740992.0: 1.0}
    dict[int64, int64] exact = {9007199254740992: 1}

    assert ints == floats and floats == ints
    assert not ints != floats
    assert ints != changed and changed != ints
    assert ints != missing and missing != ints
    assert ints != strings and strings != ints
    assert empty_ints == empty_floats and empty_floats == empty_ints
    assert empty_ints == empty_strings and empty_strings == empty_ints
    assert ints != empty_strings and empty_strings != ints
    assert rounded != nearby and nearby != rounded
    assert exact == nearby and nearby == exact

def main():
    set_comparisons()
    word_keys()
    numeric_boundaries()
    dict_comparisons()
    print("mixed key comparisons passed")
