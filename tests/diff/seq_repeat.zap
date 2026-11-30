# diff: match
# Sequence repetition with `*` matches CPython (#2176, part of #2171): `seq * n`
# and `n * seq` repeat a `str` or `list[T]` `n` times into a fresh value of the
# same type. Covered here (values printed directly, which `str`/`list` render
# identically to CPython): both operand orders, counts 1 / 0 / negative (<= 0
# yields empty), `str`, `list[int64]`, `list[str]`, an empty sequence, the
# operand left unmutated, a repeat chained with concatenation, the shallow-copy
# aliasing of a nested-list element (CPython's `[[0]] * n` gotcha), and augmented
# `s *= n` / `xs *= n` (which rebinds to the repeated value). `bytes` repetition
# lives in `seq_repeat_bytes.zap` (its value repr diverges, so it is probed by
# length / indexing / equality there, not printed).
def main():
    # str, count on either side
    print("ab" * 3)
    print(3 * "ab")
    # count 1, 0, and negative -> "", "ab", ""
    print("ab" * 1)
    print("x" * 0)
    print("x" * -2)
    # empty string repeated is still empty
    print("" * 5)
    # list[int64], count on either side
    list[int64] xs = [1, 2]
    print(xs * 3)
    print(2 * xs)
    print(len(xs * 3))
    # the operand is not mutated by repetition
    print(xs)
    # count 0 / negative / 1 on a list
    print(xs * 0)
    print(xs * -1)
    print(xs * 1)
    # empty list repeated
    list[int64] e = []
    print(e * 4)
    print(len(e * 4))
    # list[str]
    list[str] ss = ["a", "b"]
    print(ss * 2)
    # repetition chained with concatenation (left-associative): (xs*2) + xs
    print(xs * 2 + xs)
    # nested list: the repeated element is the SAME inner list (shallow),
    # so mutating it shows through every position (CPython's `[[0]] * n`).
    list[list[int64]] grid = [[0]] * 3
    print(grid)
    grid[0].append(1)
    print(grid)
    # augmented assignment rebinds to the repeated value
    str acc = "ab"
    acc *= 3
    print(acc)
    list[int64] rep = [7]
    rep *= 4
    print(rep)
