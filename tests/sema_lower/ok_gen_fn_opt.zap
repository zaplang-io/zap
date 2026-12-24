def orelse[T](Optional[T] o, T d) -> T:
    if o is None:
        return d
    return o
def main():
    Optional[int64] x = None
    print(orelse(x, 3))
