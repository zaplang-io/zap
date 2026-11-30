# diff: match
# Cross-type `==` / `!=` matches CPython exactly (#2179, epic #2171; spec #1211
# scope-point 1): heterogeneous equality is permitted and NEVER raises. Numbers
# compare by value across int/float/bool; any other differing-type pair is simply
# unequal (`==` -> False, `!=` -> True); same-type pairs use their structural
# equality; and `Optional[T]` compares by its payload (or equal to None only when
# it holds None). CPython is the oracle. (bytearray is exercised in the host
# lowering test, not here, as it is outside the issue's int/float/bool/str/bytes/
# list/None/Optional matrix.)
def main():
    # --- numeric cross-type compares BY VALUE ---
    print(1 == 1.0)  # True
    print(1 == True)  # True
    print(True == 1)  # True
    print(2 == 2.0)  # True
    print(1 == 2.0)  # False
    print(0 == False)  # True
    print(1.5 == 1)  # False
    print(1 != 1.0)  # False
    print(1 != 2.0)  # True
    print(True != 1)  # False

    # --- differing non-numeric types are simply unequal ---
    int64 i = 7
    str s = "ab"
    bytes bs = b"ab"
    list[int64] xs = [1]
    print(i == s)  # False
    print(i != s)  # True
    print(s == i)  # False
    print(i == bs)  # False
    print(i == xs)  # False
    print(xs == i)  # False
    print(xs == 1)  # False
    print(xs != 1)  # True
    print(s == bs)  # False  (str vs bytes, as in CPython)
    print(s != bs)  # True
    print(s == xs)  # False
    print(bs == xs)  # False
    print(1.0 == s)  # False
    print(True == s)  # False

    # --- same-type still uses structural equality ---
    print("ab" == "ab")  # True
    print("ab" == "ac")  # False
    print(b"ab" == b"ab")  # True
    print(b"ab" == b"ac")  # False
    print([1] == [1])  # True
    print([1] == [2])  # False
    print([1, 2] != [1, 2])  # False

    # --- `== None` on a nullable operand is total (never raises) ---
    # (A statically never-None operand like `int64 == None` is a separate,
    # deliberate compile error, ZAP4074 / #374-B3, so it is not exercised here.)
    print(s == None)  # False
    print(None == s)  # False
    print(xs == None)  # False
    print(None == None)  # True
    print(s != None)  # True
    print(None != s)  # True

    # --- Optional[T]: by payload, or equal to None when it holds None ---
    Optional[int64] some_i = 5
    Optional[int64] none_i = None
    Optional[str] some_s = "x"
    Optional[str] none_s = None
    int64 five = 5
    str ex = "x"

    print(some_i == 5)  # True  (holds 5)
    print(some_i == 6)  # False
    print(some_i == five)  # True
    print(five == some_i)  # True
    print(none_i == 5)  # False (holds None)
    print(5 == none_i)  # False
    print(some_i == None)  # False (holds a value)
    print(none_i == None)  # True
    print(some_i != None)  # True
    print(none_i != None)  # False

    # Optional vs a differently-typed value: never equal.
    print(some_i == ex)  # False (int-or-None vs str)
    print(ex == some_i)  # False
    print(some_s == 5)  # False (str-or-None vs int)
    print(some_i == some_s)  # False (5 vs "x")
    print(none_i == some_s)  # False (None vs "x")
    print(some_i == none_s)  # False (5 vs None)

    # Two differently-typed Optionals: equal only when BOTH are None.
    print(none_i == none_s)  # True
    print(none_i != none_s)  # False
    print(some_i != some_s)  # True

    # Same Optional[str] by payload.
    print(some_s == "x")  # True
    print(some_s == ex)  # True
    print(some_s == "y")  # False
    print(none_s == "x")  # False
