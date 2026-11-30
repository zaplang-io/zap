# Golden fixture (zaplang-io/zap#1922): a `*tuple` spread after a positional
# argument. `h3(a(), *t())` evaluates in written order (a, then t), expanding
# the tuple into the remaining positionals (x=1, y=20, z=30). Before the fix the
# spread was evaluated during argument classification, before the earlier
# positional (t, then a).
def a() -> int64:
    print("a")
    return 1


def t() -> (int64, int64):
    print("t")
    return (20, 30)


def h3(int64 x, int64 y, int64 z):
    print(f"x={x} y={y} z={z}")


def main():
    h3(a(), *t())
