struct P:
    int64 v

struct Holder[V]:
    dict[str, V] store

    def same(self, Holder[V] other) -> bool:
        return self.store == other.store

def main():
    Holder[P] h = Holder(store={})
    print(h.same(h))
