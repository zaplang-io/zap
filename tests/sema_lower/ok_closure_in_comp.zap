def main():
    list[fn() -> int64] fs = [(lambda: i) for i in range(3)]
    print(fs[0]())
