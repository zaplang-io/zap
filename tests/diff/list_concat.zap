# diff: match
# `list[T] + list[T]` concatenation matches CPython (#2173, part of #2171): a
# fresh list with the left operand's elements followed by the right's. The
# concatenation is a shallow copy — a NEW list that never aliases or mutates
# either operand. Covered: non-empty + non-empty, empty on either side, both
# empty, the operands left unmutated, a left-associative three-way chain,
# `list[str]`, nested `list[list[int64]]` (inner-list references copied), and
# augmented `a += b` (which rebinds to the concatenated list).
def main():
    list[int64] a = [1, 2]
    list[int64] b = [3, 4]
    print(a + b)
    print(len(a + b))
    # operands are not mutated by concatenation
    print(a)
    print(b)
    # empty on either side, and both empty
    list[int64] e = []
    print(e + a)
    print(a + e)
    print(e + e)
    print(len(e + e))
    # left-associative three-way chain
    print(a + b + a)
    # str elements
    list[str] s = ["x", "y"]
    list[str] t = ["z"]
    print(s + t)
    print(s)
    # nested lists: the inner-list references are copied shallowly
    list[list[int64]] n1 = [[1, 2], [3]]
    list[list[int64]] n2 = [[4]]
    print(n1 + n2)
    # augmented assignment rebinds `acc` to the concatenated list
    list[int64] acc = [0]
    acc += a
    print(acc)
    acc += e
    print(acc)
    acc += acc
    print(acc)
