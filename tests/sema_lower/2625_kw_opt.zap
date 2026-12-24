def f(Optional[int64] **kw) -> int64:
    return len(kw)
def main():
    print(f(a=None))
