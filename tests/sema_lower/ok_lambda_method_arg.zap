struct P:
    int64 x
    def ap(self, fn(int64) -> int64 f) -> int64:
        return f(self.x)
def main():
    print(P(1).ap(lambda x: x + 1))
