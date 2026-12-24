def app[T, R](fn(T) -> R f, T x) -> R:
    return f(x)
def inc(int64 x) -> int64:
    return x + 1
def main():
    print(app(inc, 1))
