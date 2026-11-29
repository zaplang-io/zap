# `tuple` with `Any` fields (epic #1724, issue #1728). Each `Any` field of a
# fixed tuple is a pointer to a heap-boxed `{desc, data}` pair (every
# struct-typed field is a pointer), so building the tuple heap-copies the pair
# into the field and the tuple's precise descriptor traces it. Read each field
# back by index and unbox it; a mixed tuple (an `Any` field beside a concrete
# field) keeps the concrete field unboxed.
def main():
    auto t = (Any(1), Any("two"))
    print(t[0] as int64)
    print(t[1] as str)
    auto u = (Any(3.5), 99)
    print(u[0] as float64)
    print(u[1])
