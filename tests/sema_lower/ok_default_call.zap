def g() -> int64:
    return 7
def f(int64 b = g()) -> int64:
    return b
def main():
    print(f())
