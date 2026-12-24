def f(list[int64] l = []) -> int64:
    l.append(1)
    return len(l)
def main():
    print(f(), f())
