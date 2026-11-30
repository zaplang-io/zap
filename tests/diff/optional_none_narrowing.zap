# diff: match
# Flow-narrowing an Optional through a None-guard (#2175, epic #2171, #1213,
# D-0014). A guard that rules out None narrows the guarded Optional[T] to T, so
# ordinary uses (arithmetic, a method, indexing) type-check and run instead of
# being rejected. Exercised across every narrowing site: the `is not None`
# branch body, the `else` of `is None`, the code after a diverging `is None`
# guard (early return), the right operand of `and`, and both the niche
# (Optional[str]/Optional[list]) and tagged (Optional[int64]) layouts. CPython
# is the oracle (prints 6 / 21 / 11 / -1 / 103 / HI / 7).
def after_guard(Optional[int64] a) -> int64:
    if a is None:
        return -1
    return a + 1


def main():
    Optional[int64] a = 5
    if a is not None:
        print(a + 1)
    Optional[int64] b = 20
    if b is None:
        print(-1)
    else:
        print(b + 1)
    print(after_guard(10))
    print(after_guard(None))
    Optional[int64] c = 3
    if c is not None and c > 0:
        print(c + 100)
    Optional[str] s = "hi"
    if s is not None:
        print(s.upper())
    Optional[list[int64]] xs = [7, 8, 9]
    if xs is not None:
        print(xs[0])
