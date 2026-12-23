interface Readable:
    def read(self) -> int64

struct Box[T]:
    T value

    def read(self) -> int64:
        return 7

    def items(self, int64 count = 1):
        for i in range(count):
            yield self.value

    def __str__(self) -> str:
        return "boxed"

    def scaled(self, int64 factor = 2) -> int64:
        return factor

enum Marker[T]:
    Ready

    def read(self) -> int64:
        return 9

struct Key[T]:
    T value

    def __hash__(self) -> int64:
        return 42

    def __eq__(self, Key[T] other) -> bool:
        return self.value == other.value

struct Rank[T]:
    int64 value

    def __lt__(self, Rank[T] other) -> bool:
        return self.value < other.value

def main():
    Box[str] box = Box("item")
    Readable struct_value = box
    Readable enum_value = Marker[int64].Ready
    print(struct_value.read())
    print(enum_value.read())
    print(str(struct_value))
    for value in box.items():
        print(value)
    Key[str] key = Key("key")
    dict[Key[str], int64] counts = {key: 12}
    print(counts[Key[str](value="key")])
    print(reflect_sig("Box$str.scaled"))
    print(reflect_param_has_default("Box$str.scaled", "factor"))
    list[Rank[str]] ranks = [Rank[str](value=2), Rank[str](value=1)]
    ranks.sort()
    print(ranks[0].value)
