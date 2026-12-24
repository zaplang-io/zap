struct P:
    int64 x
def main():
    P p = P(1)
    match p:
        case P(a, b):
            print(a)
        case _:
            pass
