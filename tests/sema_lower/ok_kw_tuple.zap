def f((int64, str) **kw) -> int64:
    return len(kw)
def main():
    print(f(a=(1, "x")))
