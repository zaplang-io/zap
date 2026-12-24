def main():
    list[fn(int64) -> int64] l = [lambda x: x]
    l[0] = lambda x: x + 1
    print(l[0](1))
