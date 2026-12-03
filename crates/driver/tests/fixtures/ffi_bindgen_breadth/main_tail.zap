
# triple uses the bound `LIB_SCALE` const; it is passed as a `cfn` to C.
def triple(c_int n) -> c_int:
    return n * LIB_SCALE


def main():
    # lib_scaled({bias=4}) = 12 (by-value pulled struct)
    # lib_apply(5, triple)  = 5 * 3 = 15 (C calls the cfn)
    # LIB_SCALE = 3 -> 12 + 15 + 3 = 30
    auto o = lib_opts(bias=4)
    print(lib_scaled(o) + lib_apply(5, triple) + LIB_SCALE)
