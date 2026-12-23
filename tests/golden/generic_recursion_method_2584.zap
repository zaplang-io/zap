struct Box[T]:
    T value

    def depth(self, int64 n) -> int64:
        if n == 0:
            return 0
        Box[list[T]] inner = Box([self.value])
        return 1 + inner.depth(n - 1)

def main():
    Box[int64] box = Box(1)
    print(box.depth(3))
