# #2071: a generic `fn() -> T` / `fn(T) -> U` parameter binds its type
# parameters from a lambda body, and a callable that returns nothing binds `T`
# to the unit type `None` (printed as `None`, Python parity).

def call[T](fn() -> T f) -> T:
    return f()

def apply[T, U](fn(T) -> U f, T x) -> U:
    return f(x)

def twice[T](fn() -> T f) -> list[T]:
    return [f(), f()]

def square(int64 x) -> int64:
    return x * x

def side():
    print("side ran")

def nothing() -> None:
    print("nothing ran")
    return None

struct Runner:
    str name

    def run[T](self, fn() -> T f) -> T:
        return f()

    def say(self):
        print(f"runner {self.name}")

def main():
    int64 n = 7
    # T inferred from the lambda body, no annotation anywhere.
    auto r = call(lambda: square(n))
    print(r)
    print(r + 1)
    print(call(lambda: 5))
    print(call(lambda: n))
    print(call(lambda: 2.5))
    print(call(lambda: True))
    print(call(lambda: "s"))
    print(call(lambda: [1, 2, 3]))
    # nested generic calls inside the lambda body
    print(call(lambda: call(lambda: 9)))
    # U inferred once T is known from the other argument
    print(apply(lambda x: x * 2, 21))
    print(apply(lambda x: str(x) + "!", 3))
    print(apply(lambda s: len(s), "abcd"))
    print(twice(lambda: "ab"))
    # T = None: a function / lambda that returns nothing
    auto u = call(side)
    print(u)
    auto u2 = call(lambda: side())
    print(u2)
    auto u3 = call(lambda: print("printed"))
    print(u3)
    print(call(nothing))
    None un = call(side)
    print(un)
    list[None] nones = twice(side)
    print(nones)
    print(len(nones))
    # generic methods
    Runner rn = Runner(name="a")
    print(rn.run(lambda: square(3)))
    print(rn.run(lambda: rn.say()))
    print(rn.run(side))
    # `-> None` is the same as no return annotation; `fn() -> None` is `fn()`
    fn() -> None h = side
    fn() h2 = h
    h2()
    print(nothing())
    None x = None
    print(x)
    print(f"[{x}]")
    print(str(x))
    dict[str, None] d = {"k": x}
    print(d)
    # a plain void call used as a value is `None`
    auto v = side()
    print(v)
