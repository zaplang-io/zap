def depth[T](T value, int64 n) -> int64:
    if n == 0:
        return 0
    return 1 + depth[list[T]]([value], n - 1)

def main():
    print(depth[int64](1, 3))
