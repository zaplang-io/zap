# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 8 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: id_stable_across_gc_2192 ===
# `id(x)` survives collection (#2192): under the precise, MOVING collector an
# object may be relocated, so its identity must migrate with it and stay
# unchanged. Here a long string (the movable `strobj` case the evacuator can
# relocate) and a list (a header marked in place) are `id`-tagged, then the heap
# is churned and collected while both stay live; their ids must be identical
# before and after. Only the stability relations are printed — no id value and
# no heap-byte count (those are non-deterministic).
def churn(int64 n):
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]
        auto h = "churn churn churn churn churn churn churn"

def c0_main():
    auto s = "a reasonably long heap-allocated string payload for id() #2192"
    auto xs = [10, 20, 30, 40, 50]
    auto s_before = id(s)
    auto xs_before = id(xs)
    churn(100000)
    gc.collect()
    gc.collect()
    auto s_after = id(s)
    auto xs_after = id(xs)
    # The identity survived the collections (relocation included for the string,
    # the movable case).
    print(s_before == s_after)
    print(xs_before == xs_after)
    # `id` agrees with `is` across the churn, on a list (where `is` is defined).
    auto xs2 = xs
    print(id(xs) == id(xs2))
    print(xs is xs2)
    print("ok")

# === case: omitted_default_infer ===
# A generic type argument is inferred from an *omitted* parameter's typed
# default (#1704): the no-argument call returns the default value, while an
# explicit positional or keyword argument keeps its normal precedence and
# selects its own specialization. This pins the runtime value round-trip that
# the host-only `omitted_default_infer` lowering tests cannot observe.

const int64 LEVEL = 7


def setting[T](T value = False) -> T:
    return value


def pick[T](T value = -1) -> T:
    return value


def labelled[T](T value = LEVEL) -> T:
    return value


struct Holder:
    int seed

    def choose[T](self, T value = False) -> T:
        return value


def c1_main():
    # Omitted: inferred from the `False` default.
    print(setting())
    # Explicit keyword and positional arguments win over the default.
    print(setting(value=True))
    print(setting(value="message"))
    print(setting(42))
    # A signed-literal default and a typed `const` default.
    print(pick())
    print(labelled())
    # Omitted default on a generic method.
    auto h = Holder(0)
    print(h.choose())
    print(h.choose(value="named"))

# === case: operator_derive ===
# Golden fixture: @derive(Eq, Ord, Hash, Repr) + struct dict/set keys (#52,
# D-0047). The derive generates `__eq__`/`__cmp__`/`__hash__`/`__repr__`
# field-wise, so `==`/`<` work, `print(p)` renders via `__repr__`, and the struct
# is usable as a `set`/`dict` key (the D-0043 struct-element-hashing unblock).
# The `a == b => hash(a) == hash(b)` invariant holds because the same fields feed
# `__eq__` and `__hash__`.
# The `str` field exercises content-based hashing/equality/ordering: `q`'s "a"
# is a distinct string object from `p`'s "a", but they hash and compare equal, so
# `q` hits `p`'s dict/set entry (the invariant `a == b => hash(a) == hash(b)`).
@derive(Eq, Ord, Hash, Repr)
struct Point:
    int64 x
    str tag

def c2_main():
    auto p = Point(x=1, tag="a")
    auto q = Point(x=1, tag="a")
    auto r = Point(x=1, tag="b")
    if p == q:
        print("p == q")
    if p < r:
        print("p < r")
    print(p)
    # A set of struct keys, hashed/compared via the derived dunders.
    auto s = {p, r}
    print(len(s))
    if q in s:
        print("q in s")
    auto t = Point(x=9, tag="z")
    if t in s:
        print("t in s")
    else:
        print("t not in s")
    # A dict keyed by structs: `q` hits `p`'s entry (q == p, same hash).
    auto d = {p: 100, r: 200}
    print(d[q])
    print(d[r])

# === case: operator_index_call ===
# Golden fixture: indexing, call, len, and contains overloading (#52, D-0047).
# `a[i]` -> `a.__getitem__(i)`, `a(n)` -> `a.__call__(n)`, `len(a)` ->
# `a.__len__()`, `x in a` -> `a.__contains__(x)`.
struct Ramp:
    int64 base
    int64 size

    def __getitem__(self, int64 i) -> int64:
        return self.base + i

    def __call__(self, int64 n) -> int64:
        return self.base * n

    def __len__(self) -> int64:
        return self.size

    def __contains__(self, int64 v) -> bool:
        return v >= self.base and v < self.base + self.size

def c3_main():
    auto g = Ramp(base=10, size=3)
    print(g[5])
    print(g(4))
    print(len(g))
    if 11 in g:
        print("11 in g")
    if 99 in g:
        print("99 in g")
    else:
        print("99 not in g")

# === case: reflected_ops_runtime ===
# Golden: reflected binary operators execute end-to-end (#1201, epic #1189).
#
# Host tests (the crates/sema reflected cases and crates/ir/tests/
# reflected_ops_lower.rs) prove reflected operators type-check and lower to the
# reflected call; this fixture RUNS them and asserts the produced value — the
# arithmetic set over a value-struct left (#1180/#1194), the scalar-left case,
# reflected bitwise/shift with a built-in left, reflected comparison (#1198),
# and a reflected dunder that RAISES, caught by try/except (the throwing_call /
# invoke path, so the unwind is catchable).

value struct Stamp:
    int64 n

# A package-style "right" operand that supplies reflected handlers for a left it
# does not own (the datetime-utils `dt + rd` shape, modeled with local structs):
# `Stamp` defines no `__add__`/`__sub__`, so `s + d` / `s - d` fall through to
# `d.__radd__(s)` / `d.__rsub__(s)`.
struct Delta:
    int64 by

    def __radd__(self, Stamp s) -> Stamp:
        return Stamp(n=s.n + self.by)

    def __rsub__(self, Stamp s) -> Stamp:
        return Stamp(n=s.n - self.by)

# Scalar-left multiply: `k * v` has a built-in (f64) left, so it dispatches to
# `v.__rmul__(k)`.
value struct Vec:
    f64 x

    def __rmul__(self, f64 k) -> Vec:
        return Vec(x=self.x * k)

# Reflected bitwise / shift with a built-in (int64) left operand.
struct Mask:
    int64 bits

    def __rand__(self, int64 n) -> int64:
        return n & self.bits

    def __rlshift__(self, int64 n) -> int64:
        return n << self.bits

# Reflected comparison (#1198): `__rcmp__` returns the sign of `left <=> self`,
# so the relationals derive like the forward single-method `__cmp__`; `__req__`
# handles `==` / `!=`.
struct Money:
    int64 cents

    def __rcmp__(self, int64 n) -> int64:
        if n < self.cents:
            return -1
        if n > self.cents:
            return 1
        return 0

    def __req__(self, int64 n) -> bool:
        return n == self.cents

# A reflected dunder that raises: the operator lowers the reflected call through
# `throwing_call` (invoke), so the raise unwinds and is catchable.
struct Guard:
    int64 limit

    def __radd__(self, Stamp s) -> Stamp:
        if s.n > self.limit:
            raise ValueError("over limit")
        return Stamp(n=s.n + 1)

def c4_main():
    Stamp s = Stamp(n=10)
    Delta d = Delta(by=3)
    Stamp a = s + d
    Stamp b = s - d
    print(a.n)
    print(b.n)

    Vec v = 2.0 * Vec(x=4.0)
    print(v.x)

    print(12 & Mask(bits=10))
    print(1 << Mask(bits=4))

    print(3 < Money(cents=5))
    print(7 < Money(cents=5))
    print(5 == Money(cents=5))
    print(4 == Money(cents=5))

    Stamp ok = Stamp(n=20) + Guard(limit=50)
    print(ok.n)
    try:
        Stamp over = Stamp(n=100) + Guard(limit=50)
        print(over.n)
    except ValueError as e:
        print("caught", e)

# === case: type_alias ===
# Golden fixture: transparent type aliases end-to-end (#606, D-0092).
#
# A plain alias (`Count = int64`) and two generic aliases — one to a tuple
# (`Pair[T] = (T, T)`) and one to a user generic struct (`Boxed[T] = Box[T]`) —
# all resolve to their targets with the SAME identity (an alias is not a new
# nominal type). The generic aliases participate in monomorphization alongside
# the D-0017 generics: `Pair[int64]` resolves to `(int64, int64)` and
# `Boxed[int64]` to the `Box[int64]` instance. An alias and its spelled-out type
# are therefore interchangeable in signatures and collections.
struct Box[T]:
    T value
    def get(self) -> T:
        return self.value

type Count = int64
type Pair[T] = (T, T)
type Boxed[T] = Box[T]

def double(Count n) -> Count:
    return n + n

def mk_pair(Count a, Count b) -> Pair[int64]:
    return (a, b)

def c5_main():
    Count c = 21
    print(double(c))

    auto p = mk_pair(3, 4)
    print(p[0])
    print(p[1])

    Boxed[int64] b = Box(7)
    print(b.get())

    list[Count] xs = [1, 2, 3]
    Count total = 0
    for x in xs:
        total = total + x
    print(total)

    dict[str, Count] table = {}
    table["k"] = 9
    print(table["k"])

# === case: typed_attr_2191_set ===
# Typed `setattr(p, "f", v)` (#2191): a compile-time-constant name on a plain
# struct is exactly the field store `p.f = v` — a bare value, NOT an `Any` box
# (the dynamic `@reflect` form requires `Any(v)`). The stored value reads back
# with its real type, through either `getattr` or direct field access.
struct P:
    int64 x
    str label

def c6_main():
    P p = P(1, "old")
    setattr(p, "x", 42)  # exactly `p.x = 42`
    setattr(p, "label", "new")  # exactly `p.label = "new"`
    print(getattr(p, "x"))  # typed read-back
    print(getattr(p, "label"))
    print(p.x)  # and direct access agrees
    print(p.label)

    setattr(p, "x", getattr(p, "x") + 100)  # read-modify-write
    print(p.x)

# === case: variadic_args ===
# Golden fixture: variadic parameters (#397, FN-4). A `TYPE... name` parameter
# is received as a `list` (SPEC §7, D-0038): the callee iterates it, takes its
# `len`, and indexes it; the caller packs the trailing arguments into that list,
# so a bare call passes an empty one. Also exercises a fixed parameter preceding
# the variadic. Reduced to scalar prints so the golden does not depend on repr.
def sum_all(int64... nums) -> int64:
    auto total = 0
    for n in nums:
        total = total + n
    return total


def scaled_sum(int64 factor, int64... nums) -> int64:
    auto total = 0
    for n in nums:
        total = total + n
    return factor * total


def count(int64... nums) -> int64:
    return len(nums)


def first(int64... nums) -> int64:
    return nums[0]


def c7_main():
    print(sum_all())
    print(sum_all(1, 2, 3))
    print(sum_all(10, 20))
    print(scaled_sum(3, 1, 2, 3))
    print(count())
    print(count(5, 6, 7, 8))
    print(first(9, 8, 7))

def main():
    print("== case: id_stable_across_gc_2192 ==")
    c0_main()
    print("== case: omitted_default_infer ==")
    c1_main()
    print("== case: operator_derive ==")
    c2_main()
    print("== case: operator_index_call ==")
    c3_main()
    print("== case: reflected_ops_runtime ==")
    c4_main()
    print("== case: type_alias ==")
    c5_main()
    print("== case: typed_attr_2191_set ==")
    c6_main()
    print("== case: variadic_args ==")
    c7_main()
