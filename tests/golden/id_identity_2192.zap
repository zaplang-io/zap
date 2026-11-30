# `id(x)` object identity (#2192): the stable integer identity of a reference
# object. The locked guarantee is `a is b` iff `id(a) == id(b)`, with a unique
# identity per simultaneously-live object. This fixture pins the *relations*
# only — never an id value or any heap/address detail, which are not stable
# across runs or GC backends.
def main():
    auto a = [1, 2, 3]
    auto b = a
    auto c = [1, 2, 3]
    # Two bindings to the SAME object: equal id, and `is` true.
    print(id(a) == id(b))
    print(a is b)
    # Two DISTINCT objects of equal value: different id, and `is` false.
    print(id(a) == id(c))
    print(a is c)
    # `id` agrees with `is` on every pair (the locked equivalence).
    print((id(a) == id(b)) == (a is b))
    print((id(a) == id(c)) == (a is c))
    # A reference object's identity is a positive integer (nonzero token).
    print(id(a) > 0)
    print(id(c) > 0)
