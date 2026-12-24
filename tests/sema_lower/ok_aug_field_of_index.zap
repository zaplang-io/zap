struct P:
    int64 x
def main():
    list[P] l = [P(1)]
    l[0].x += 1
    print(l[0].x)
