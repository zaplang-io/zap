# Golden fixture: operator-dunder overloading by operand type + abs/divmod/sum
# struct dispatch (zaplang-io/zap#2270 — the CORE capability behind the
# Duration/timedelta operator parity #1750). `Q` wraps an int count and defines
# the timedelta-shaped overload set: `*` by int OR float, `/` and `//` with a
# per-operand RETURN type (int operand -> Q, Q operand -> the ratio/quotient),
# the reflected `__rmul__`, `__abs__`, `__divmod__`, and `__add__`. The runtime
# values prove the RIGHT overload is selected and returns the RIGHT type — the
# thing `zap ir` (lowering only) cannot show. Gated by the LLVM `full`/`arm64`
# CI jobs (local Docker/LLVM is down).
struct Q:
    int64 n
    def __mul__(self, int64 k) -> Q:
        return Q(n=self.n * k)
    def __mul__(self, float64 k) -> Q:
        return Q(n=int64(float64(self.n) * k))
    def __rmul__(self, int64 k) -> Q:
        return Q(n=self.n * k)
    def __truediv__(self, int64 k) -> Q:
        return Q(n=self.n // k)
    def __truediv__(self, Q other) -> float64:
        return float64(self.n) / float64(other.n)
    def __floordiv__(self, int64 k) -> Q:
        return Q(n=self.n // k)
    def __floordiv__(self, Q other) -> int64:
        return self.n // other.n
    def __abs__(self) -> Q:
        return Q(n=abs(self.n))
    def __divmod__(self, Q other) -> (int64, int64):
        return (self.n // other.n, self.n % other.n)
    def __add__(self, Q other) -> Q:
        return Q(n=self.n + other.n)

def main():
    auto q = Q(n=10)
    # `*` selects the int overload then the float overload — both -> Q.
    print((q * 3).n)  # 30
    print((q * 2.5).n)  # 25
    # Reflected `__rmul__` for an int on the left.
    print((2 * q).n)  # 20
    # `/` by an int -> Q; `/` by a Q -> the float ratio (different return type).
    print((q / 2).n)  # 5
    auto q4 = Q(n=4)
    print(q / q4)  # 2.5
    # `//` by an int -> Q; `//` by a Q -> the int quotient.
    print((q // 3).n)  # 3
    print(q // q4)  # 2
    # abs -> __abs__.
    print(abs(Q(n=-7)).n)  # 7
    # divmod -> __divmod__ (a 2-tuple).
    (int64, int64) dm = divmod(q, Q(n=3))
    print(dm[0])  # 3
    print(dm[1])  # 1
    # sum over a struct list folds via __add__: no start, with a start, and over
    # an empty list seeded by a start.
    list[Q] xs = [Q(n=1), Q(n=2), Q(n=3)]
    print(sum(xs).n)  # 6
    print(sum(xs, Q(n=10)).n)  # 16
    list[Q] empty = []
    print(sum(empty, Q(n=99)).n)  # 99
