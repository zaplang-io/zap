def f(uint8... xs) -> int64:
    int64 t = 0
    for x in xs:
        t += int64(x)
    return t
def main():
    print(f(uint8(1)))
