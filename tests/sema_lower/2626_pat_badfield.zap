struct P:
    int64 x
def main():
    P p = P(1)
    match p:
        case P(y=a):
            print(a)
        case _:
            pass
