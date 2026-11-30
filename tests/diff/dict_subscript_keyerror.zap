# diff: match
# Indexing a `dict` with a MISSING key raises a catchable `KeyError` (#2174),
# exactly like CPython — a present key still returns its value. Caught here so
# both engines exit 0 with the same stdout; the uncaught counterpart is
# dict_subscript_keyerror_uncaught.zap. Dict iteration order is unspecified
# (D-0235) and never observed here.
def main():
    dict[int64, int64] d = {1: 10, 2: 20}
    # present int key -> value
    print(d[1])
    print(d[2])
    # missing int key -> KeyError, caught by the exact type
    try:
        print(d[9])
    except KeyError:
        print("int-miss")
    # KeyError is a LookupError (CPython hierarchy), so a LookupError handler
    # also catches it
    try:
        print(d[7])
    except LookupError:
        print("lookup-miss")
    # str keys behave the same
    dict[str, int64] names = {"a": 1, "b": 2}
    print(names["a"])
    try:
        print(names["z"])
    except KeyError:
        print("str-miss")
    # `d[k] OP= v` reads with the same semantics: a missing key raises before the
    # combine, so the dict is NOT silently seeded from zero
    try:
        d[42] += 1
    except KeyError:
        print("aug-miss")
    print(len(d))
    print("done")
