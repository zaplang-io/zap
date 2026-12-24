def g(int64 x) -> int64:
    return x
def f(fn(int64) -> int64 h = g) -> int64:
    return h(1)
def main():
    print(f())
