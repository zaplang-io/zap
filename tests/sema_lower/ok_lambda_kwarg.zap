def g(int64 a, fn(int64) -> int64 f = lambda x: x) -> int64:
    return f(a)
def main():
    print(g(1, f=lambda x: x + 5))
