# diff: match
# Tuple truthiness matches CPython (#2172): a tuple is truthy iff it is non-empty
# (`len(t) > 0`), a compile-time constant since arity is static. Previously this
# ICE'd lowering. Covers a conditional expression, a plain `if`, `not`, and the
# `and`/`or` operands — over a non-empty tuple (incl. a mixed-type one, which is
# still a valid truthiness operand) and the empty tuple.
def main():
    auto c = (1, 2, 3)
    print("T" if c else "F")
    auto e = ()
    print("T" if e else "F")
    auto mixed = (1, "a", 3.0)
    print("T" if mixed else "F")
    if c:
        print("c-truthy")
    if not e:
        print("e-empty")
    print(str(c and True))
    print(str(e or False))
