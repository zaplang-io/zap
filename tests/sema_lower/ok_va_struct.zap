struct P:
    int64 x
def f(P... xs) -> int64:
    return len(xs)
def main():
    print(f(P(1)))
