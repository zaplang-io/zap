struct P:
    int64 x
def f(P **kw) -> int64:
    return len(kw)
def main():
    print(f(a=P(1)))
