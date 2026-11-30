# Golden fixture (zaplang-io/zap#1922): a mix of a leading positional and two
# out-of-order keyword arguments. `h3(a(), z=c(), y=b())` evaluates the
# expressions in written order (a, c, b), then binds them by position/name
# (x=1, y=2, z=3). Before the fix the keyword arguments evaluated in parameter
# order (a, b, c).
def a() -> int64:
    print("a")
    return 1


def b() -> int64:
    print("b")
    return 2


def c() -> int64:
    print("c")
    return 3


def h3(int64 x, int64 y, int64 z):
    print(f"x={x} y={y} z={z}")


def main():
    h3(a(), z=c(), y=b())
