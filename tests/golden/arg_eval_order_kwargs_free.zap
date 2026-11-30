# Golden fixture (zaplang-io/zap#1922): a free function's keyword arguments are
# evaluated left-to-right in the order they are WRITTEN, then bound to
# parameters by name — binding never reorders evaluation (Python semantics).
# The side-effecting helpers pin the order: `h(y=b(), x=a())` must print "b"
# then "a" (written order), while the values still reach the right parameters
# (x=a()=1, y=b()=2). Before the fix the arguments evaluated in parameter order
# (a, b).
def a() -> int64:
    print("a")
    return 1


def b() -> int64:
    print("b")
    return 2


def h(int64 x, int64 y):
    print(f"x={x} y={y}")


def main():
    h(y=b(), x=a())
