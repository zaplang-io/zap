# diff: match
# Keyword arguments are evaluated left-to-right in the order written, then bound
# to parameters by name — binding never reorders evaluation (zaplang-io/zap#1922,
# matching CPython's documented evaluation order). With `xs = [1, 2]`,
# `h(y=xs.pop(), x=xs.pop())` pops in written order: `y` takes the first pop (2)
# and `x` the second (1), so the output is `x=1 y=2` under both languages. Before
# the fix Zap evaluated the keywords in parameter order (x's pop first), diverging
# from CPython.
def h(int64 x, int64 y):
    print(f"x={x} y={y}")


def main():
    list[int64] xs = [1, 2]
    h(y=xs.pop(), x=xs.pop())
