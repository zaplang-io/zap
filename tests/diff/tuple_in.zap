# diff: match
# Tuple membership `x in (a, b, c)` matches CPython (#2172): the disjunction of
# the per-field equalities, compared in order. Previously this ICE'd lowering.
# Covers a present and an absent element, the empty tuple, a single-element
# tuple, nested-tuple membership (element-wise `==`), a cross-numeric probe
# (`2.0 == 2`), and the `not in` negation.
def main():
    auto c = (1, 2, 3)
    print(str(2 in c))
    print(str(5 in c))
    print(str(1 not in c))
    print(str(5 not in c))
    auto e = ()
    print(str(1 in e))
    auto one = (7,)
    print(str(7 in one))
    print(str(8 in one))
    auto words = ("foo", "bar", "baz")
    print(str("bar" in words))
    print(str("qux" in words))
    auto nested = ((1, 2), (3, 4))
    print(str((3, 4) in nested))
    print(str((5, 6) in nested))
    print(str(2.0 in c))
