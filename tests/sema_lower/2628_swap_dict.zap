def main():
    dict[str, int64] d = {"a": 1, "b": 2}
    d["a"], d["b"] = (d["b"], d["a"])
    print(d)
