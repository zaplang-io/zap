struct P:
    int64 x
    int64 y
def main():
    P p = P(1, 2)
    p.x, p.y = (p.y, p.x)
    print(p.x)
