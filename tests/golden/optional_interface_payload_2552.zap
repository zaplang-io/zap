interface Reading:
    def read(self) -> int64

struct Measure:
    int64 number

    def read(self) -> int64:
        return self.number

struct Holder:
    Optional[Reading] item = None

struct Direct:
    Reading item

enum Maybe:
    Just(Reading r)
    Nothing

def wrapped(int64 number) -> Optional[Reading]:
    Reading item = Measure(number)
    return Optional.Some(item)

def in_field(Reading item) -> Holder:
    return Holder(item=Optional.Some(item))

def store(
    Holder holder,
    list[Optional[Reading]] readings,
    dict[str, Optional[Reading]] by_name,
):
    Reading item = Measure(3)
    holder.item = Optional.Some(item)
    item = Measure(4)
    readings.append(Optional.Some(item))
    item = Measure(5)
    by_name["item"] = Optional.Some(item)

def nullable(bool present) -> Optional[Reading]:
    Reading item = None
    if present:
        item = Measure(6)
    return Optional.Some(item)

def implicit(bool present) -> Optional[Reading]:
    Reading item = None
    if present:
        item = Measure(7)
    return item

def direct(bool present) -> Direct:
    Reading item = None
    if present:
        item = Measure(8)
    return Direct(item=item)

def just(Reading item) -> Maybe:
    return Maybe.Just(item)

def generic[T](T x) -> Optional[T]:
    return Optional.Some(x)

def pair(int64 n) -> (int64, str):
    return (n, "pair")

def tuple_payload(int64 n) -> Optional[(int64, str)]:
    return Optional.Some(pair(n))

def clobber(int64 depth) -> int64:
    # Reuse the stack of the frames that built the values above.
    list[int64] xs = [depth, depth + 1, depth + 2]
    if depth == 0:
        return xs[0]
    return clobber(depth - 1) + xs[2]

def main():
    auto value = wrapped(1)
    auto holder = in_field(Measure(2))
    auto some_null = nullable(False)
    auto some_set = nullable(True)
    auto wrap_null = implicit(False)
    auto wrap_set = implicit(True)
    auto direct_null = direct(False)
    auto direct_set = direct(True)
    auto m = just(Measure(9))
    auto g = generic(Measure(10))
    auto t = tuple_payload(11)
    print(clobber(8))
    print(value.unwrap().read())
    print(holder.item.unwrap().read())
    list[Optional[Reading]] readings = []
    dict[str, Optional[Reading]] by_name = {}
    store(holder, readings, by_name)
    print(clobber(8))
    print(holder.item.unwrap().read())
    print(readings[0].unwrap().read())
    print(by_name["item"].unwrap().read())
    print(some_null.is_none())
    print(some_set.unwrap().read())
    print(wrap_null.is_none())
    print(wrap_set.unwrap().read())
    print(direct_null.item is None)
    print(direct_set.item.read())
    match m:
        case Maybe.Just(r):
            print(r.read())
        case Maybe.Nothing:
            print("nothing")
    print(g.unwrap().read())
    auto n, label = t.unwrap()
    print(n)
    print(label)
