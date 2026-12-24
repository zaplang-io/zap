def f() -> int64:
    return 1
def main():
    dict[str, fn() -> int64] a = {"a": f}
    print(a == a)
