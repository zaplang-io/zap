# diff: match
# `bytes * n` / `n * bytes` repetition matches CPython (#2176, part of #2171): a
# fresh `bytes` with the operand's payload repeated `n` times (`n <= 0` yields
# empty). The result is probed by length, byte indexing (-> int), and equality
# against a literal `bytes`, keeping this case focused on the repetition
# semantics; direct `b'...'` rendering of bytes is covered by `bytes_repr.zap`
# (#2178). Covered: both operand orders, counts 1 / 0 / negative, and an empty
# operand.
def main():
    bytes bs = b"ab" * 3
    print(len(bs))  # 6
    print(bs[0])  # 97
    print(bs[-1])  # 98
    print(bs == b"ababab")  # True
    # count on the left
    print(3 * b"ab" == b"ababab")  # True
    # count 1, 0, negative
    print(b"xy" * 1 == b"xy")  # True
    print(len(b"xy" * 0))  # 0
    print(len(b"xy" * -5))  # 0
    # empty operand repeated is still empty
    print(len(b"" * 9))  # 0
    print(b"" * 9 == b"")  # True
