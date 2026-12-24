struct NoCmp:
    int64 v

def main():
    Optional[NoCmp] a = Optional.Some(NoCmp(1))
    Optional[NoCmp] b = Optional.Some(NoCmp(2))
    print(a < b)
