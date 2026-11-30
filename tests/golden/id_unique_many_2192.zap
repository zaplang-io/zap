# `id(x)` is unique among simultaneously-live objects (#2192): the collision-
# redraw at first assignment guarantees no two live objects share an identity,
# which is what makes `a is b` iff `id(a) == id(b)` hold. Build many distinct
# live objects, gather their ids into a set, and assert the set size equals the
# object count. Deterministic: only counts are printed.
def main():
    list[list[int64]] objs = []
    for i in range(0, 2000):
        objs.append([i])
    set[int64] ids = set[int64]()
    for o in objs:
        ids.add(id(o))
    print(len(objs))
    print(len(ids))
    print(len(objs) == len(ids))
