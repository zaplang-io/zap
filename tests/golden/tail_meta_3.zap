# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: posonly_params ===
# Positional-only parameters (#602, epic #614 D10). The bare `/` separator makes
# every parameter before it positional-only: it can only be filled positionally,
# never by name. Parameters after `/` keep accepting positional OR keyword, and
# `/` composes with the `*` keyword-only separator (I#496).

def f(str a, str b, /, str c) -> str:
    # a, b positional-only; c positional-or-keyword.
    return a + b + c

def g(int64 x, /, int64 y, *, int64 z) -> int64:
    # x positional-only; y positional-or-keyword; z keyword-only.
    return x * 100 + y * 10 + z

def c0_main():
    print(f("x", "y", "z"))  # positional-only args filled positionally
    print(f("x", "y", c="z"))  # trailing param supplied by name
    print(str(g(1, 2, z=3)))  # y positional
    print(str(g(1, y=2, z=3)))  # y by name

# === case: soft_contextual_keywords ===
# Golden fixture: soft (contextual) keywords (#1405 `scope`; #1411 `select`,
# `match`, `case`; epic #1413). Each word is a keyword ONLY in its statement /
# clause slot and an ordinary identifier everywhere else. This program uses all
# four as a struct field, a function parameter, a named-argument label, an
# attribute read and a plain local variable — in the SAME program as the
# `match`/`case`, `scope` and `select` statement forms — and runs to a
# deterministic result (single-producer scope join + a pre-filled select).


struct Token:
    str scope
    str match
    str select
    str case


def tag(str match, str case) -> str:
    # `match` and `case` as ordinary parameters and expressions.
    return match + "/" + case


def deposit(channel[str] ch, str v):
    ch <- v


def c1_main():
    # Named-argument labels that are soft keywords.
    auto t = Token(scope="read", match="exact", select="id", case="a")
    # Attribute reads whose names are soft keywords.
    print(t.scope)  # read
    print(t.match)  # exact
    print(t.select)  # id
    print(t.case)  # a
    print(tag(match=t.match, case=t.case))  # exact/a

    # `match` / `case` KEYWORD form over an attribute literally named `match`.
    match t.match:
        case "exact":
            print("hit")  # hit
        case _:
            print("miss")

    # `scope` and `select` remain live local variables.
    auto scope = t.select
    auto select = t.scope
    print(scope + "-" + select)  # id-read

    # `scope` KEYWORD form (structured concurrency) alongside the `scope`
    # variable above; the single worker's result is drained after the join, so
    # the output is deterministic.
    auto ch = channel[str](1)
    scope:
        spawn deposit(ch, scope)
    print(<-ch)  # id

    # `select` KEYWORD form alongside the `select` variable above; the channel
    # is pre-filled and the sole case is ready, so the result is deterministic.
    auto sc = channel[str](1)
    sc <- select
    select:
        case got = <-sc:
            print(got)  # read

# === case: struct_field_defaults ===
# Golden fixture (#461, D-0038): a struct field with a declared default is
# initialized even when the caller omits it at construction. `Box()` must
# behave exactly like `Box(xs=[])`; before the fix the omitted `list` default
# was left null and `.append` SIGSEGV'd (and other pointer defaults read null
# silently). Covers scalar, str, list, and nested-struct defaults, with
# fully- and partially-omitted construction, plus mutable-default freshness.

struct Point:
    int64 x = 1
    int64 y = 2

struct Config:
    int64 n = 7
    str label = "def"
    list[int64] xs = []
    Point origin = Point(x=3, y=4)

def dump(Config c):
    print(c.n)
    print(c.label)
    print(len(c.xs))
    print(c.origin.x)
    print(c.origin.y)

def c2_main():
    # Fully omitted: every field comes from its default.
    auto a = Config()
    a.xs.append(10)  # would SIGSEGV on a null list before #461
    dump(a)  # 7 / def / 1 / 3 / 4

    # Partially omitted: n given, the rest defaulted. The mutable `[]` default
    # is a fresh list, independent of `a.xs`.
    auto b = Config(n=100)
    b.xs.append(20)
    b.xs.append(21)
    dump(b)  # 100 / def / 2 / 3 / 4
    print(len(a.xs))  # still 1 — a.xs and b.xs are distinct objects

    # Explicit form of the fully-omitted case: identical output.
    auto c = Config(n=7, label="def", xs=[], origin=Point(x=3, y=4))
    c.xs.append(10)
    dump(c)  # 7 / def / 1 / 3 / 4

    # A struct built from scalar defaults only.
    auto p = Point()
    print(p.x)  # 1
    print(p.y)  # 2

# === case: variadic_method_args ===
# Golden fixture: variadic parameters on a STRUCT METHOD (#1218, D-0038). A
# `TYPE... name` method parameter is "received as a `list`" (SPEC §7) exactly
# like a free function's: the callee iterates it, takes its `len`, and indexes
# it, and the caller packs the trailing arguments into that one list — so a bare
# `recv.m()` passes an EMPTY list, not nothing. The defect (#1218) was that the
# method call site forwarded the receiver alone (or the receiver plus each
# vararg separately), an argument-count mismatch the native backend rejected
# with "Incorrect number of arguments passed to called function!".
#
# Covers, for a struct method: zero / one / many trailing arguments; a receiver
# whose own field state (`self.offset`) is threaded alongside the collected
# list; element USE (iteration and `len` per element, and indexing) to prove the
# arguments become real list items and not just a count; and a fixed parameter
# preceding the variadic.
struct Counter:
    int64 offset

    def count(self, bytes... args) -> int64:
        return self.offset + len(args)

    def total_len(self, bytes... parts) -> int64:
        auto n = self.offset
        for p in parts:
            n = n + len(p)
        return n

    def tally(self, int64 base, bytes... parts) -> int64:
        return base + len(parts)

    def first_len(self, bytes... parts) -> int64:
        return len(parts[0])


def c3_main():
    auto c0 = Counter(0)
    auto c10 = Counter(10)
    # Zero / one / many — the bare call materializes an empty list.
    print(c0.count())
    print(c0.count(b"a"))
    print(c0.count(b"a", b"b"))
    print(c0.count(b"a", b"b", b"c"))
    # Receiver state is still threaded alongside the collected list.
    print(c10.count())
    print(c10.count(b"x", b"y"))
    # Elements are real list items: iterate and take each element's `len`.
    print(c0.total_len())
    print(c0.total_len(b"ab", b"cde"))
    print(c10.total_len(b"ab", b"cde"))
    # A fixed parameter preceding the variadic.
    print(c0.tally(100))
    print(c0.tally(100, b"a", b"b"))
    # Indexing the collected list.
    print(c0.first_len(b"hello"))
    print(c0.first_len(b"hi", b"there"))

def main():
    print("== case: posonly_params ==")
    c0_main()
    print("== case: soft_contextual_keywords ==")
    c1_main()
    print("== case: struct_field_defaults ==")
    c2_main()
    print("== case: variadic_method_args ==")
    c3_main()
