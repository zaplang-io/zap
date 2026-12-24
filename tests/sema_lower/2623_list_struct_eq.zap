struct P:
    int64 x
def main():
    list[P] a = [P(1)]
    print(a == a)
