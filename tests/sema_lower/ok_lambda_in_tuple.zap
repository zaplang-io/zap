def main():
    (fn(int64) -> int64, int64) t = (lambda x: x, 1)
    print(t[0](1))
