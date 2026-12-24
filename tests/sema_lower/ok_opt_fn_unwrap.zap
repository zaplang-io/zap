def g(int64 x) -> int64:
    return x
def main():
    Optional[fn(int64) -> int64] f = g
    print(f.unwrap()(1))
