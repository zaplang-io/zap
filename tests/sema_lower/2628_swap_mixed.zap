struct P:
    int64 x
def main():
    P p = P(1)
    list[int64] l = [2]
    p.x, l[0] = (l[0], p.x)
