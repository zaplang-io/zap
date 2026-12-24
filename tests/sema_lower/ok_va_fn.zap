def g() -> int64:
    return 1
def f(fn() -> int64... xs) -> int64:
    return xs[0]()
def main():
    print(f(g))
