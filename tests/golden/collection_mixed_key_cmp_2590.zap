# Mixed key representations still compare by membership (#2590).

enum Switch:
    OFF
    ON

enum Signal:
    LOW
    HIGH

def same[T, U](set[T] a, set[U] b) -> bool:
    return a == b

def set_comparisons():
    set[int64] ints = {1, -2, 0}
    set[float64] floats = {-0.0, 1.0, -2.0}
    set[float64] more = {1.0, -2.0, 0.0, 0.5}
    set[str] strings = {"1", "-2", "0"}
    set[bytes] raw = {b"1", b"-2", b"0"}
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
    assert raw != strings and strings != raw and strings.isdisjoint(raw)
    assert not (ints <= strings or strings >= ints)
    assert not (strings <= ints or ints >= strings)
    assert empty_ints == empty_floats and empty_ints == empty_strings
    assert empty_strings != ints and ints != empty_strings
    assert empty_strings < ints and ints > empty_strings
    assert empty_ints <= empty_strings and empty_strings >= empty_ints
    assert not empty_strings > empty_ints
    assert same(ints, floats) and not same(ints, strings)
    assert ints.issubset(more) and more.issuperset(ints)
    assert not more.issubset(ints) and not ints.issuperset(more)
    assert ints.issubset([0.0, 1.0, -2.0, 1.0])
    assert ints.issuperset((1.0, -2.0))
    assert not ints.isdisjoint([1.0, 1.5])
    assert ints.isdisjoint([1.5, 2.0])
    assert ints.isdisjoint(strings) and strings.isdisjoint(ints)
    assert empty_ints.issubset(strings) and strings.issuperset(empty_ints)
    assert ints.issuperset([])

def hashable_predicates():
    set[Hashable] mixed = {1, "x"}
    set[int64] one = {1}
    set[int64] two = {2}
    set[int64] empty = set[int64]()
    list[Hashable] items = [1, "x"]

    assert mixed.issuperset(one) and one.issubset(mixed)
    assert not (mixed.issubset(one) or one.issuperset(mixed))
    assert not (mixed.issuperset(two) or two.issubset(mixed))
    assert not (mixed.isdisjoint(one) or one.isdisjoint(mixed))
    assert mixed.isdisjoint(two) and two.isdisjoint(mixed)
    assert mixed.issuperset(empty) and empty.issubset(mixed)
    assert mixed.isdisjoint(empty) and empty.isdisjoint(mixed)
    assert one.issubset(items) and not one.issuperset(items)
    assert not one.isdisjoint(items) and two.isdisjoint(items)
    assert len(mixed) == 2 and len(one) == 1 and len(items) == 2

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
    set[Signal] signals = {Signal.HIGH}
    set[float64] on = {1.0}
    dict[bool, str] bool_keys = {True: "yes", False: "no"}
    dict[float64, str] float_keys = {1.0: "yes", 0.0: "no"}

    assert zero_one == ints and ints == zero_one
    assert zero_one == floats and floats == zero_one
    assert not (two <= zero_one or fractional <= zero_one)
    assert letters == codepoints and codepoints == letters
    assert letters == float_codepoints and float_codepoints == letters
    assert switches == on and on == switches
    assert switches == signals and signals == switches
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
    set[int64] highest_exact = {9223372036854774784}
    set[float64] highest_exact_float = {9223372036854774784.0}
    set[float64] below_range = {-9223372036854777856.0}
    set[float64] infinite = {1e308 * 2.0, -1e308 * 2.0, 0.0}

    assert one != fraction and fraction != one
    assert zero != subnormal and subnormal != zero
    assert rounded != nearby and nearby != rounded
    assert not (rounded <= nearby or nearby <= rounded)
    assert not nearby.issuperset(rounded)
    assert not nearby.issubset([9007199254740993])
    assert nearby.isdisjoint(rounded)
    assert nearby.isdisjoint([9007199254740993])
    assert exact == nearby and nearby == exact
    assert lowest == lowest_float and lowest_float == lowest
    assert highest != out_of_range and out_of_range != highest
    assert highest_exact == highest_exact_float and highest_exact_float == highest_exact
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

def tuple_and_nested_keys():
    set[(int64, int64)] ints = {(1, 2)}
    set[(float64, int64)] floats = {(1.0, 2)}
    set[(float64, int64)] fractions = {(1.5, 2)}
    set[(int64, int64)] zero = {(0, 2)}
    set[(float64, int64)] negative_zero = {(-0.0, 2)}
    set[(int64, int64)] rounded = {(9007199254740993, 2)}
    set[(float64, int64)] nearby = {(9007199254740992.0, 2)}
    set[(char, (int64, bool))] chars = {("x"[0], (1, True))}
    set[(str, (float64, int64))] strs = {("x", (1.0, 1))}
    set[(str, (float64, int64))] bad_bool = {("x", (1.0, 3))}
    set[(str, (float64, int64))] long_str = {("xx", (1.0, 1))}
    set[(str, int64)] disjoint = {("1", 2)}
    dict[(int64, int64), int64] left = {(1, 2): 8}
    dict[(float64, int64), int64] right = {(1.0, 2): 8}
    dict[(str, int64), int64] other = {("1", 2): 8}

    assert ints == floats and floats == ints and ints <= floats and floats >= ints
    assert ints != fractions and fractions != ints
    assert zero == negative_zero and negative_zero == zero
    assert rounded != nearby and nearby != rounded
    assert chars == strs and strs == chars
    assert chars != bad_bool and bad_bool != chars
    assert chars != long_str and long_str != chars
    assert ints != disjoint and not ints <= disjoint
    assert left == right and right == left
    assert left != other and other != left
    assert ints.issubset(floats) and chars.issuperset(strs)

def wrapped_comparisons():
    set[int64] ints = {1}
    set[float64] floats = {1.0}
    Optional[set[int64]] opt_ints = Optional.Some(ints)
    Optional[set[float64]] opt_floats = Optional.Some(floats)
    list[set[int64]] int_list = [ints]
    list[set[float64]] float_list = [floats]
    dict[str, set[int64]] int_dict = {"x": ints}
    dict[str, set[float64]] float_dict = {"x": floats}
    dict[int64, dict[int64, int64]] nested_ints = {1: {1: 2}}
    dict[float64, dict[float64, float64]] nested_floats = {1.0: {1.0: 2.0}}

    assert opt_ints == opt_floats and opt_floats == opt_ints
    assert int_list == float_list and float_list == int_list
    assert floats in int_list and ints in float_list
    assert int_dict == float_dict and float_dict == int_dict
    assert nested_ints == nested_floats and nested_floats == nested_ints

def main():
    set_comparisons()
    hashable_predicates()
    word_keys()
    numeric_boundaries()
    dict_comparisons()
    tuple_and_nested_keys()
    wrapped_comparisons()
    print("mixed key comparisons passed")
