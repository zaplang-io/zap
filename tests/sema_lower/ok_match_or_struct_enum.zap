enum E:
    A(int64 v)
    B(int64 w)
def main():
    E e = E.A(1)
    match e:
        case E.A(x) | E.B(x):
            print(x)
