# An empty list literal needs no member conversion (#2591).

def empty_oset[T]() -> oset[T]:
    return oset[T]([])

def main():
    oset[str] names = oset[str]([])
    oset[char] letters = oset[char]([])
    oset[float64] floats = oset[float64]([])
    oset[int64] ints = oset[int64]([])
    oset[bool] flags = oset[bool]([])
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
