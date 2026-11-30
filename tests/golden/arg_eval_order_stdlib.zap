# Golden fixture (zaplang-io/zap#1922): a seam (built-in module) call with
# out-of-order keyword arguments. `logging.log(msg=str(b()), level=a())`
# evaluates in written order (b, then a); the seam dispatch reorders the
# keywords into the declared positional order (level, msg) only for binding.
# The level a()=10 is below the default WARNING threshold, so nothing is written
# to the log stream — the helpers' stdout is the sole observation. Before the
# fix the seam reorder also reordered evaluation, printing a, then b.
def a() -> int64:
    print("a")
    return 10


def b() -> int64:
    print("b")
    return 2


def main():
    logging.log(msg=str(b()), level=a())
