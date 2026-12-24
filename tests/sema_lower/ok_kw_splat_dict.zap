def f(int64 **kw) -> int64:
    return len(kw)
def main():
    dict[str, int64] d = {"a": 1}
    print(f(**d))
