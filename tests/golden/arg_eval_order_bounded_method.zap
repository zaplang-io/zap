# Golden fixture (zaplang-io/zap#1922): a method called on a bounded generic
# receiver `T: Sink` (static conformance dispatch). Inside `run[T]`, the call
# `s.accept(y=b(), x=a())` evaluates in written order (b, a) and binds by name
# (x=1, y=2). Before the fix the bound method's keyword arguments evaluated in
# parameter order (a, b).
interface Sink:
    def accept(self, int64 x, int64 y) -> int64


struct Rec:
    int64 seq
    def accept(self, int64 x, int64 y) -> int64:
        print(f"x={x} y={y}")
        return x * 10 + y


def a() -> int64:
    print("a")
    return 1


def b() -> int64:
    print("b")
    return 2


def run[T: Sink](T s):
    print(s.accept(y=b(), x=a()))


def main():
    Rec r = Rec(seq=0)
    run(r)
