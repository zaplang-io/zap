struct P:
    int64 x
def mk() -> P:
    return P(1)
def main():
    mk().x = 2
