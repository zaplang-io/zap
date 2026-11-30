# diff: match
# Lexicographic tuple ordering `<` / `<=` / `>` / `>=` matches CPython (#1870,
# #2059): the first differing element decides (by that element's own ordering),
# and equal tuples compare equal. Previously every ordering operator ICE'd
# lowering (the interned tuple struct id ran off the declared-struct name
# table). Covers all four operators, equal tuples and equal prefixes, 1-/2-/3+-
# element tuples, str elements, mixed element types, and nested tuples.
def main():
    # All four operators on a strictly-smaller left tuple.
    print(str((1, 2) < (1, 3)))
    print(str((1, 2) <= (1, 3)))
    print(str((1, 2) > (1, 3)))
    print(str((1, 2) >= (1, 3)))
    # Equal tuples: `<`/`>` are False, `<=`/`>=` are True.
    print(str((1, 2) < (1, 2)))
    print(str((1, 2) <= (1, 2)))
    print(str((1, 2) > (1, 2)))
    print(str((1, 2) >= (1, 2)))
    # A strictly-greater left tuple (first element decides).
    print(str((2, 0) < (1, 9)))
    print(str((2, 0) > (1, 9)))
    # Single-element tuples.
    print(str((1,) < (2,)))
    print(str((2,) < (1,)))
    # Three elements, differing only in the last (equal prefix walked through).
    print(str((1, 2, 3) < (1, 2, 4)))
    print(str((1, 2, 4) <= (1, 2, 3)))
    print(str((1, 2, 3) >= (1, 2, 3)))
    # str elements: lexicographic by element, first element decides.
    print(str(("a", "b") < ("a", "c")))
    print(str(("b", "a") < ("a", "z")))
    print(str(("a", "b") <= ("a", "b")))
    # Mixed element types: the leading int decides without reaching the str.
    print(str((1, "a") < (2, "b")))
    print(str((2, "a") < (1, "b")))
    # Mixed, equal leading int: the str element decides.
    print(str((1, "a") < (1, "b")))
    print(str((1, "b") > (1, "a")))
    # Nested tuples: the inner tuples compare element-wise, recursively.
    print(str(((1, 2), (3, 4)) < ((1, 2), (3, 5))))
    print(str(((1, 2), (3, 5)) < ((1, 2), (3, 4))))
    print(str(((1, 2), (3, 4)) <= ((1, 2), (3, 4))))
    # Comparison result bound into a variable, then used.
    auto b = (1, 2) < (1, 3)
    print(str(b))
