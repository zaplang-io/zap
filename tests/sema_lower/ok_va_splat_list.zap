def f(int64... xs) -> int64:
    return len(xs)
def main():
    list[int64] l = [1, 2]
    print(f(*l))
