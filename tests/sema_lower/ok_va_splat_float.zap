def f(float64... xs) -> int64:
    return len(xs)
def main():
    list[float64] l = [1.0]
    print(f(*l))
