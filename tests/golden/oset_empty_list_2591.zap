# An empty list literal needs no member conversion (#2591).

def empty_oset[T]() -> oset[T]:
    return oset[T]([])

def empty_set[T]() -> set[T]:
    return set[T]([])

def record_index(list[int64] calls) -> int64:
    calls.append(1)
    return 0

def empty_iterables():
    oset[str] from_tuple = oset[str](())
    oset[str] from_comp = oset[str]([x for x in []])
    oset[str] from_index = oset[str]([[]][0])
    set[str] from_empty_list = set[str]([])
    set[str] set_tuple = set[str](())
    set[str] set_comp = set[str]([x for x in []])
    set[str] set_index = set[str]([[]][0])
    set[str] generic_set = empty_set[str]()
    list[int64] calls = []
    oset[str] evaluated = oset[str]([[]][record_index(calls)])

    assert len(from_tuple) == 0 and len(from_comp) == 0 and len(from_index) == 0
    assert len(from_empty_list) == 0 and len(set_tuple) == 0
    assert len(set_comp) == 0 and len(set_index) == 0 and len(generic_set) == 0
    assert len(evaluated) == 0 and calls == [1]
    set_index.add("x")
    from_index.add("x")
    assert "x" in set_index and "x" in from_index

def main():
    empty_iterables()
    oset[str] names = oset[str]([])
    oset[char] letters = oset[char]([])
    oset[float64] floats = oset[float64]([])
    oset[int64] ints = oset[int64]([])
    oset[bool] flags = oset[bool]([])
    # The formatter removes parentheses from the tuple in a constructor index.
    # The host test also exercises the parenthesized spelling.
    oset[(int64, str)] pairs = oset[int64, str]([])
    oset[str] generic = empty_oset[str]()
    oset[str] populated = oset[str](["b", "a", "b"])
    list[str] empty_names = []
    oset[str] copied = oset[str](empty_names)

    assert len(names) == 0 and len(letters) == 0
    assert len(floats) == 0 and len(ints) == 0 and len(flags) == 0
    assert len(pairs) == 0 and len(generic) == 0 and len(copied) == 0
    assert len(populated) == 2
    assert populated.get(0) == "b" and populated.get(1) == "a"

    names.add("a")
    letters.add("a"[0])
    floats.add(1.5)
    flags.add(True)
    pairs.add((1, "one"))
    assert len(names) == 1 and "a" in names
    assert len(letters) == 1 and "a"[0] in letters
    assert len(floats) == 1 and 1.5 in floats
    assert len(flags) == 1 and True in flags
    assert len(pairs) == 1 and (1, "one") in pairs
    assert len(generic) == 0 and len(copied) == 0
    print("empty oset construction passed")
