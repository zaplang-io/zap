@derive(Eq)
struct P:
    int64 x
def main():
    tuple[P] a = tuple[P]([P(1)])
    print(a == a)
