def app[T, R](fn(T) -> R f, T x) -> R:
    return f(x)
def main():
    print(app(lambda x: x + 1, 1))
