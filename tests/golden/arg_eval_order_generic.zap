# Golden fixture (zaplang-io/zap#1922): a generic function instantiated at
# int64. Out-of-order keyword arguments `h(y=b(), x=a())` evaluate in written
# order (b, a) and bind by name (x=1, y=2). Before the fix a generic call
# evaluated its keyword arguments in parameter order (a, b).
def a() -> int64:
    print("a")
    return 1


def b() -> int64:
    print("b")
    return 2


def h[T](T x, T y):
    print(f"x={x} y={y}")


def main():
    h(y=b(), x=a())
