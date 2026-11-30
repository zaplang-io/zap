# Golden fixture (#2174): `d[k]` with a MISSING key raises a catchable `KeyError`
# (exc id 7, under LookupError ⊂ Exception), matching CPython — it is no longer a
# silent zero/default read. A present key still returns its value, the read half
# of `d[k] OP= v` raises the same way, and `.get(k[, default])` stays the
# non-raising lookup. Exercised across int / str / float keys and the three
# catching levels (exact KeyError, LookupError, Exception). Dict iteration order
# is unspecified (D-0235) and never observed here. The uncaught counterpart is
# dict_keyerror_uncaught.zap.
def main() -> int64:
    dict[int64, int64] d = {1: 10, 2: 20}
    # present int keys -> values
    print(d[1])
    print(d[2])
    # missing int key -> caught by the exact type
    try:
        print(d[9])
    except KeyError:
        print("int-miss")
    # KeyError is a LookupError, so a LookupError handler also catches it
    try:
        print(d[7])
    except LookupError:
        print("lookup-miss")
    # ... and so does a broad Exception handler
    try:
        print(d[5])
    except Exception:
        print("exc-miss")
    # str keys behave the same
    dict[str, int64] names = {"a": 1}
    print(names["a"])
    try:
        print(names["z"])
    except KeyError:
        print("str-miss")
    # float keys behave the same
    dict[float64, int64] fd = {1.5: 7}
    print(fd[1.5])
    try:
        print(fd[2.5])
    except KeyError:
        print("float-miss")
    # `d[k] OP= v` reads with the same semantics: a missing key raises before the
    # combine, so the dict is NOT silently seeded from zero
    try:
        d[42] += 1
    except KeyError:
        print("aug-miss")
    print(len(d))
    # `.get()` remains the non-raising lookup: present -> value, absent -> default
    print(d.get(1).unwrap_or(-1))
    print(d.get(99).unwrap_or(-1))
    print("done")
    return 0
