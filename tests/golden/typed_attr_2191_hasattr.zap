# Typed `hasattr(p, "f")` (#2191): a compile-time `bool` fold on a plain or
# `value struct` (via the `const_bools` channel, like `issubclass`/`callable`).
# True iff the constant name is a declared DATA FIELD; an unknown name — or a
# METHOD name — folds to False (v1 exposes data fields only; method reflection
# is deferred). The receiver is not evaluated, exactly like `issubclass`.
struct P:
    int64 x
    str label

    def area(self) -> int64:
        return self.x

value struct V:
    int64 a
    int64 b

def main():
    P p = P(1, "o")
    print(hasattr(p, "x"))  # True — data field
    print(hasattr(p, "label"))  # True — data field
    print(hasattr(p, "missing"))  # False — unknown name
    print(hasattr(p, "area"))  # False — a method, not a data field in v1

    V v = V(1, 2)
    print(hasattr(v, "a"))  # True — value struct data field
    print(hasattr(v, "z"))  # False

    if hasattr(p, "label"):  # usable as a compile-time branch
        print("has label")
