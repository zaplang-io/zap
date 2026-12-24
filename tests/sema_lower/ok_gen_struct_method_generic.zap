struct Box[T]:
    T v
    def get(self) -> T:
        return self.v
def main():
    Box[str] b = Box[str]("a")
    print(b.get())
    list[Box[int64]] l = [Box[int64](1)]
    print(l[0].get())
