enum E:
    A(fn(int64) -> int64 f)
def main():
    E e = E.A(lambda x: x)
