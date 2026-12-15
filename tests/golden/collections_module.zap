# Golden fixture: the `collections` module (#972, epic #966) — the Python
# `collections` conveniences, each a generic prelude struct over the built-in
# `dict`/`list` (#812), pure prelude Zap with no runtime C.
#
#   * Counter[K]     — a multiset/tally; missing keys read 0; `most_common`,
#                      `elements`, `total`, add/subtract, and `+`/`-` (which
#                      drop non-positive counts).
#   * defaultdict[K,V] — autovivifies a missing key from a `fn() -> V` factory,
#                      enabling the `d[key].append(x)` grouping idiom; `in` /
#                      `get` are read-only and never create the key.
#   * OrderedDict[K,V] — an insertion-ordered map (a real gap: built-in `dict`
#                      order is unspecified/seeded, D-0235), with `move_to_end`
#                      and `delete`.
#
# Determinism note (D-0235): the backing `dict` has no defined iteration order,
# so this fixture asserts only order-independent facts — counts, totals, a
# `most_common` over DISTINCT counts, and `elements` via its length — plus the
# OrderedDict surface, whose order IS defined (insertion order). It never prints
# raw `Counter`/`defaultdict` key order.
import collections

def mk_list() -> list[int64]:
    list[int64] e = []
    return e

def zero() -> int64:
    return 0

def main():
    # --- Counter: construct from an iterable; missing key reads 0 ---
    collections.Counter[str] c = collections.Counter(["a", "b", "a", "c", "a", "b"])
    print("count", c["a"], c["b"], c["c"], c["z"])
    print("len_total", len(c), c.total())
    print("contains", "a" in c, "z" in c)

    # --- most_common: distinct counts => fully deterministic order ---
    auto mc = c.most_common(2)
    print("mc2", mc[0][0], mc[0][1], mc[1][0], mc[1][1])
    auto mcall = c.most_common()
    print("mcall", len(mcall), mcall[2][0], mcall[2][1])

    # --- elements(): 3 a + 2 b + 1 c = 6 (order unspecified, so assert len) ---
    print("elements", len(c.elements()))

    # --- add / subtract: non-positive counts are KEPT (Python subtract) ---
    c.add("a")
    c.add("d", 5)
    c.subtract("b", 10)
    print("after", c["a"], c["d"], c["b"])

    # --- arithmetic + / - : non-positive results are DROPPED (Python) ---
    collections.Counter[str] c1 = collections.Counter(["x", "x", "y"])
    collections.Counter[str] c2 = collections.Counter(["x", "z"])
    auto added = c1 + c2
    print("added", added["x"], added["y"], added["z"], len(added))
    auto subbed = c1 - c2
    print("subbed", subbed["x"], subbed["y"], subbed["z"], len(subbed))

    # --- defaultdict(list): the grouping idiom d[key].append(x) ---
    collections.defaultdict[str, list[int64]] groups = collections.defaultdict(mk_list)
    groups["apples"].append(1)
    groups["apples"].append(2)
    groups["pears"].append(3)
    print("groups", len(groups["apples"]), len(groups["pears"]), len(groups))
    print("groups_in", "apples" in groups, "grapes" in groups)
    # read-only membership must NOT create the key
    print("groups_len_stable", len(groups))
    # get(fallback) is read-only too
    auto empty = mk_list()
    print("groups_get", len(groups.get("grapes", empty)), len(groups))

    # --- defaultdict(int): the accumulate idiom ---
    collections.defaultdict[str, int64] tally = collections.defaultdict(zero)
    tally["hits"] = tally["hits"] + 1
    tally["hits"] = tally["hits"] + 1
    tally["miss"] = tally["miss"] + 1
    print("tally", tally["hits"], tally["miss"], len(tally))

    # --- OrderedDict: insertion order is DEFINED and deterministic ---
    collections.OrderedDict[str, int64] od = collections.OrderedDict()
    od["one"] = 1
    od["two"] = 2
    od["three"] = 3
    od["two"] = 20
    print("od_keys", od.keys()[0], od.keys()[1], od.keys()[2])
    print("od_vals", od.values()[0], od.values()[1], od.values()[2])
    print("od_len", len(od))
    od.move_to_end("one")
    print("od_moved", od.keys()[0], od.keys()[1], od.keys()[2])
    od.delete("three")
    print("od_del", len(od), od.keys()[0], od.keys()[1])
    print("od_get", od.get("missing", 0 - 1), od.get("one", 0))
    print("od_in", "two" in od, "three" in od)

    # A signed count survives until the operation has combined both operands.
    collections.Counter[str] left = collections.Counter()
    collections.Counter[str] right = collections.Counter()
    left["a"] = -2
    left["unchanged"] = 4
    left["negative"] = -5
    left["zero"] = 0
    right["a"] = 5
    right["b"] = 3
    right["c"] = -7
    right["negative"] = 2
    auto signed_sum = left + right
    assert signed_sum["a"] == 3
    assert signed_sum["b"] == 3
    assert signed_sum["unchanged"] == 4
    assert len(signed_sum) == 3
    right["a"] = -5
    auto signed_diff = left - right
    assert signed_diff["a"] == 3
    assert signed_diff["c"] == 7
    assert signed_diff["unchanged"] == 4
    assert len(signed_diff) == 3
    assert left["a"] == -2
    assert right["a"] == -5
    assert len(left.most_common(-1)) == 0
    assert len(left.most_common(0)) == 0
    assert len(left.most_common()) == 4
    assert len(left.most_common(100)) == 4

    collections.Counter[bool] flags = collections.Counter([True, True, False])
    assert flags[True] == 2
    assert flags.most_common(1)[0] == (True, 2)
    assert len(flags.elements()) == 3
    list[char] letters = list("éaé")
    collections.Counter[char] chars = collections.Counter(letters)
    assert chars[letters[0]] == 2
    assert chars.most_common(1)[0] == (letters[0], 2)
    assert len(chars.elements()) == 3

    flags[True] += 3
    assert flags[True] == 5
    tally["new"] += 4
    tally["new"] *= 2
    assert tally["new"] == 8
    od["one"] -= 1
    assert od["one"] == 0
    exercise_augmented_index()
    exercise_truthiness()
    exercise_nested_defaults()
    exercise_collection_rendering()
    exercise_ordered_endpoints()
    exercise_mapping_protocol()
    exercise_chain_map()
    exercise_multisets()

struct IndexAccess:
    list[str] trace
    int64 value

    def __getitem__(self, str key) -> int64:
        self.trace.append(key)
        return self.value

    def __setitem__(self, str key, int64 value):
        self.trace.append(key)
        self.value = value

def operand(IndexAccess target) -> IndexAccess:
    target.trace.append("base")
    return target

def subscript(IndexAccess target) -> str:
    target.trace.append("index")
    return "key"

def increment(IndexAccess target) -> int64:
    target.trace.append("rhs")
    return 2

def exercise_augmented_index():
    IndexAccess target = IndexAccess(trace=[], value=5)
    operand(target)[subscript(target)] += increment(target)
    assert target.trace == ["base", "index", "key", "rhs", "key"]
    assert target.value == 7

struct Counted:
    int64 count

    def __len__(self) -> int64:
        return self.count

struct ExplicitTruth:
    def __len__(self) -> int64:
        return 3

    def __bool__(self) -> bool:
        return False

def exercise_truthiness():
    auto empty = Counted(count=0)
    auto full = Counted(count=1)
    assert not empty
    assert bool(full)
    assert not bool(ExplicitTruth())
    if empty:
        assert False
    while empty:
        assert False
    assert (1 if full else 0) == 1
    assert bool(empty or full)
    assert not bool(full and empty)
    collections.Counter[str] c = collections.Counter()
    collections.defaultdict[str, int64] d = collections.defaultdict(zero)
    collections.OrderedDict[str, int64] o = collections.OrderedDict()
    auto q = deque[int64]()
    assert not (bool(c) or bool(d) or bool(o) or bool(q))
    c["a"] = 0
    d["a"] = 0
    o["a"] = 0
    q.append(0)
    assert bool(c) and bool(d) and bool(o) and bool(q)

def make_counter() -> collections.Counter[str]:
    return collections.Counter()

def make_ordered() -> collections.OrderedDict[str, int64]:
    return collections.OrderedDict()

def make_defaultdict() -> collections.defaultdict[str, int64]:
    return collections.defaultdict(zero)

def make_counter_group() -> list[collections.Counter[str]]:
    return []

def exercise_nested_defaults():
    collections.defaultdict[str, collections.Counter[str]] counters = collections.defaultdict(
        make_counter,
    )
    collections.defaultdict[str, collections.OrderedDict[str, int64]] ordered = collections.defaultdict(
        make_ordered,
    )
    collections.defaultdict[str, collections.defaultdict[str, int64]] defaults = collections.defaultdict(
        make_defaultdict,
    )
    collections.defaultdict[str, list[collections.Counter[str]]] groups = collections.defaultdict(
        make_counter_group,
    )
    counters["a"].add("b")
    ordered["a"]["b"] = 2
    defaults["a"]["b"] += 3
    groups["a"].append(counters["a"])
    assert counters["a"]["b"] == 1
    assert ordered["a"]["b"] == 2
    assert defaults["a"]["b"] == 3
    assert groups["a"][0]["b"] == 1
    assert len(counters["independent"]) == 0

def exercise_collection_rendering():
    collections.Counter[str] c = collections.Counter(["b", "a", "b"])
    assert str(c) == "Counter({'b': 2, 'a': 1})"
    assert repr(c) == f"{c}"
    c["a"] = -1
    assert repr(c) == "Counter({'b': 2, 'a': -1})"
    collections.OrderedDict[str, int64] o = collections.OrderedDict()
    o["b"] = 2
    o["a"] = 1
    assert repr(o) == "OrderedDict({'b': 2, 'a': 1})"
    collections.defaultdict[str, int64] d = collections.defaultdict(zero)
    assert str(d) == "defaultdict(<factory>, {})"
    d["a"] = 42
    assert str(d) == "defaultdict(<factory>, {'a': 42})"

def exercise_ordered_endpoints():
    collections.OrderedDict[str, int64] d = collections.OrderedDict(
        [("a", 1), ("b", 2), ("a", 3), ("c", 4)],
    )
    assert d.keys() == ["a", "b", "c"]
    d.move_to_end("c", last=False)
    assert d.keys() == ["c", "a", "b"]
    d.move_to_end("c", last=False)
    assert reversed(d) == ["b", "a", "c"]
    assert d.popitem(last=False) == ("c", 4)
    assert d.popitem() == ("b", 2)
    assert d.keys() == ["a"]
    d.move_to_end("a")
    assert d.popitem() == ("a", 3)
    d["new"] = 5
    assert d.keys() == ["new"]
    try:
        d.move_to_end("missing")
        assert False
    except KeyError:
        pass
    try:
        d.delete("missing")
        assert False
    except KeyError:
        pass
    try:
        print(d["missing"])
        assert False
    except KeyError:
        pass
    d.delete("new")
    try:
        d.popitem()
        assert False
    except KeyError:
        pass

def exercise_mapping_protocol():
    collections.Counter[str] c = collections.Counter(["b", "a", "b"])
    assert sorted(c) == ["a", "b"]
    assert dict(c) == {"a": 1, "b": 2}
    int64 total = 0
    for key in c:
        total += c[key]
    assert total == 3
    assert len(c.items()) == 2
    assert len(c.values()) == 2
    auto copy = c.copy()
    assert copy == c
    assert copy.pop("b") == 2
    assert copy.setdefault("a", 99) == 1
    del copy["missing"]
    assert copy != c
    copy.clear()
    assert len(copy) == 0 and len(c) == 2
    try:
        copy.pop("missing")
        assert False
    except KeyError:
        pass

    dict[str, int64] base = {"a": 11}
    collections.defaultdict[str, int64] d = collections.defaultdict(zero, base=base)
    base["a"] = 99
    assert list(d) == ["a"]
    assert d.get("a").unwrap_or(-1) == 11
    assert d.get("missing").is_none()
    assert len(d) == 1
    assert d.setdefault("b", 2) == 2
    d.update({"b": 3, "c": 4})
    auto dcopy = d.copy()
    assert dcopy == d
    del dcopy["c"]
    assert "c" in d and not "c" in dcopy
    assert dcopy.pop("b") == 3
    dcopy.clear()
    assert dcopy["a"] == 0

    collections.OrderedDict[str, int64] o = collections.OrderedDict(
        [("a", 1), ("b", 2)],
    )
    assert list(o) == ["a", "b"]
    assert o.get("missing").is_none()
    assert o.get("b").unwrap_or(0) == 2
    auto ocopy = o.copy()
    assert ocopy == o
    ocopy.move_to_end("a")
    assert ocopy != o
    assert dict(ocopy) == dict(o)
    del ocopy["b"]
    assert ocopy.setdefault("c", 3) == 3
    assert ocopy.pop("a") == 1
    assert list(ocopy) == ["c"]
    ocopy.clear()
    assert len(ocopy) == 0

def exercise_chain_map():
    dict[str, int64] defaults = {"a": 1, "b": 2}
    dict[str, int64] overrides = {"a": 3}
    auto chain = collections.ChainMap(overrides, defaults)
    assert chain["a"] == 3
    assert chain["b"] == 2
    assert dict(chain) == {"a": 3, "b": 2}
    assert len(chain) == 2 and len(chain.maps) == 2
    assert "b" in chain and not "c" in chain
    assert sorted(chain) == ["a", "b"]
    defaults["c"] = 4
    assert chain["c"] == 4
    chain["a"] = 5
    assert overrides["a"] == 5 and defaults["a"] == 1
    del chain["a"]
    assert chain["a"] == 1
    try:
        del chain["b"]
        assert False
    except KeyError:
        pass
    try:
        print(chain["missing"])
        assert False
    except KeyError:
        pass
    auto child = chain.new_child()
    child["b"] = 8
    assert chain["b"] == 2 and child["b"] == 8
    assert child.parents["b"] == 2
    collections.ChainMap[str, int64] empty = collections.ChainMap()
    assert len(empty) == 0 and len(empty.maps) == 1
    empty["first"] = 9
    assert len(empty.parents) == 0
    collections.deque[str] q = collections.deque[str]()
    q.append("alias")
    assert q.pop() == "alias"

def exercise_multisets():
    auto letters = collections.Counter("abca")
    list[char] input = list("abca")
    assert letters[input[0]] == 2
    collections.Counter[int64] from_set = collections.Counter({1, 2, 3})
    auto from_generator = collections.Counter((x for x in [1, 1, 2]))
    assert from_set[1] == 1 and from_generator[1] == 2

    collections.Counter[str] a = collections.Counter(["a", "a", "b"])
    collections.Counter[str] b = collections.Counter(["a", "c"])
    assert a.get("absent", -7) == -7
    assert a.get("a", -7) == 2
    assert not a <= b and not a >= b
    assert (a & b)["a"] == 1
    assert len(a & b) == 1
    auto joined = a | b
    assert joined > a and a < joined
    assert joined["c"] == 1 and joined["a"] == 2
    a.update(b)
    a.update({"b": 2})
    a.update({"c", "d"})
    a.subtract(b)
    a.subtract(["a", "b"])
    a.subtract({"a": 3})
    assert a["a"] == -2 and a["b"] == 2
    assert (+a)["a"] == 0 and (-a)["a"] == 2
    assert len(-a) == 1
    auto alias = a
    a += b
    assert alias == a and not "a" in alias
    a -= b
    assert alias == a and not "c" in alias
