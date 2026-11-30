# Golden fixture (zaplang-io/zap#1922): a struct method's keyword arguments.
# `p.h(y=b(), x=a())` evaluates in written order (b, a) and binds by name
# (x=1, y=2) after the implicit `self`. Before the fix a method call evaluated
# its keyword arguments in parameter order (a, b).
def a() -> int64:
    print("a")
    return 1


def b() -> int64:
    print("b")
    return 2


struct P:
    int64 tag
    def h(self, int64 x, int64 y):
        print(f"tag={self.tag} x={x} y={y}")


def main():
    P p = P(tag=9)
    p.h(y=b(), x=a())
