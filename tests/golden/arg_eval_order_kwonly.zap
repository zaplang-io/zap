# Golden fixture (zaplang-io/zap#1922): keyword-only parameters (the bare `*`
# separator, SPEC §7 / D-0095). Supplied out of order, `h(y=b(), x=a())` still
# evaluates in written order (b, a) and binds by name (x=1, y=2). Before the fix
# it evaluated in parameter order (a, b).
def a() -> int64:
    print("a")
    return 1


def b() -> int64:
    print("b")
    return 2


def h(*, int64 x, int64 y):
    print(f"x={x} y={y}")


def main():
    h(y=b(), x=a())
