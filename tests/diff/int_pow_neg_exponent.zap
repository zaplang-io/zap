# diff: match
# #2177 (was probe B2 of epic #374 / NUM-5): an all-integer `**` with a
# statically-constant NEGATIVE exponent promotes to a float, matching CPython
# exactly (`2 ** -1 == 0.5`), instead of the old `ValueError`. A non-negative
# constant exponent keeps the wrapping-int64 result (D-0019), so `2 ** 0` is the
# int `1` and `2 ** 3` the int `8`; a negative base is fine (`(-2) ** -1` is
# `-0.5`); and a float base is unchanged. See
# decisions/lang/2177-int-pow-negative-exponent.md.
#
# CPython and Zap both print:
#   0.5
#   0.25
#   1
#   8
#   -0.5
#   0.25
#   0.01
#   0.5
def main():
    print(2 ** (-1))
    print(2 ** (-2))
    print(2 ** 0)
    print(2 ** 3)
    print((-2) ** (-1))
    print((-2) ** (-2))
    print(10 ** (-2))
    print(2.0 ** (-1))
