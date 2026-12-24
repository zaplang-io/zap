def f(int64 a, *, int64 b = 2) -> int64:
    return a + b
def main():
    print(f(1), f(1, b=3))
