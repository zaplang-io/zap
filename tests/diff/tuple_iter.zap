# diff: match
# Iterating a homogeneous fixed tuple matches CPython (#2172): its fields are
# visited in order. Previously this was rejected as "not iterable". Covers an
# int tuple (sum), a str tuple (concatenation), the empty tuple (zero
# iterations), a single-element tuple, nested-tuple iteration with unpacking,
# `break`/`continue` in the body, and a comprehension / `sum` over a tuple.
def main():
    auto s = 0
    for x in (1, 2, 3):
        s = s + x
    print(s)
    auto acc = ""
    for w in ("a", "b", "c"):
        acc = acc + w
    print(acc)
    auto n = 0
    for x in ():
        n = n + 1
    print(n)
    for x in (42,):
        print(x)
    auto total = 0
    for a, b in ((1, 2), (3, 4)):
        total = total + a * b
    print(total)
    auto hits = 0
    for x in (1, 2, 3, 4, 5):
        if x == 2:
            continue
        if x == 4:
            break
        hits = hits + x
    print(hits)
    print(str([x * x for x in (1, 2, 3)]))
    print(sum((10, 20, 30)))
