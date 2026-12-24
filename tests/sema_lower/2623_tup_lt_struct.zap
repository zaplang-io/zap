struct P:
    int64 x
def main():
    print((P(1), 1) < (P(2), 1))
