struct NoEq:
    int64 v

def main():
    Optional[NoEq] a = Optional.Some(NoEq(1))
    Optional[NoEq] b = Optional.Some(NoEq(1))
    print(a == b)
