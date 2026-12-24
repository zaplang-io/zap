struct P:
    int64 x
    def m(self, int64... xs) -> int64:
        return len(xs)
def main():
    print(P(1).m(1, 2))
