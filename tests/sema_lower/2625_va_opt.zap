def f(Optional[int64]... xs) -> int64:
    return len(xs)
def main():
    print(f(1, None))
