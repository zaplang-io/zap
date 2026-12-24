def main():
    dict[str, set[int64]] d = {"a": {1}}
    d["a"] |= {2}
    print(d)
