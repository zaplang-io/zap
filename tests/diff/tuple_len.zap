# diff: match
# `len(tuple)` matches CPython (#2172): the tuple's static arity. Previously this
# ICE'd lowering. Covers the empty, single-element, multi-element, mixed-type,
# and nested tuples, a tuple bound to a variable, and `len` inside an expression.
def main():
    print(len(()))
    print(len((7,)))
    print(len((1, 2, 3)))
    print(len((1, "a", 3.0)))
    print(len(((1, 2), (3, 4))))
    auto c = (10, 20, 30, 40)
    print(len(c))
    print(len(c) * 2)
    print(str(len(c) == 4))
