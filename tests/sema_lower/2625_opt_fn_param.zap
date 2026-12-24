def g(int64 x) -> int64:
    return x
def h(Optional[fn(int64) -> int64] f = None) -> int64:
    if f is not None:
        return f(1)
    return 0
def main():
    print(h(g))
