def f((int64, int64)... xs) -> int64:
    return len(xs)
def main():
    print(f((1, 2)))
