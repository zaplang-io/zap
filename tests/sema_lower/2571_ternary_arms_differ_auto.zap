struct Box[T]:
    T v

    def get(self) -> T:
        return self.v

def main():
    Box[int64] b = Box[int64](v=1)
    auto x = b.v if True else "q"
    print(x)
