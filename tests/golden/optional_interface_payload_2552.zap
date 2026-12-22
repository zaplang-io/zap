interface Reading:
    def read(self) -> int64

struct Measure:
    int64 number

    def read(self) -> int64:
        return self.number

struct Holder:
    Optional[Reading] item = None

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

def main():
    auto value = wrapped(1)
    auto holder = in_field(Measure(2))
    print(value.unwrap().read())
    print(holder.item.unwrap().read())
    list[Optional[Reading]] readings = []
    dict[str, Optional[Reading]] by_name = {}
    store(holder, readings, by_name)
    print(holder.item.unwrap().read())
    print(readings[0].unwrap().read())
    print(by_name["item"].unwrap().read())
    print(nullable(False).is_none())
    print(nullable(True).unwrap().read())
