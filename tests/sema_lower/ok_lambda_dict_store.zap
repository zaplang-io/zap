def main():
    dict[str, fn(int64) -> int64] d = {}
    d["a"] = lambda x: x + 1
    print(d["a"](1))
