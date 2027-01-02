# A None receiver skips both generated and user-defined renderers (#2572).
struct Measure:
    int64 number

struct Outer:
    Measure inner = None

@derive(Repr)
struct Derived:
    int64 number

struct Custom:
    int64 number

    def __str__(self) -> str:
        return "display"

    def __repr__(self) -> str:
        return "debug"

def main():
    Measure m = None
    print(m)
    print(str(m))
    print(repr(m))
    print(f"<{m}>")
    print(Outer())
    list[Measure] items = [m, Measure(7), None]
    print(items)
    print((m, 1))
    dict[str, Measure] lookup = {"k": m}
    print(lookup)
    Derived d = None
    print(d, Derived(8))
    Custom c = None
    print(c, repr(c), [c, Custom(1)])
    try:
        assert False, c
    except AssertionError as e:
        print(str(e))
    c = Custom(2)
    print(c, repr(c))
