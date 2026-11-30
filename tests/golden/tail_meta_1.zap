# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 26 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import datetime
import math
import random

# === case: builtin_deprecated ===
# Golden fixture: the `@deprecated` built-in decorator (I#472, D-0109).
#
# `@deprecated` is a function/method decorator. It generates NO code — the
# decorated body lowers unchanged — and emits a non-fatal use-site *warning*
# (ZAP5124) at each call site during compilation. The warning goes to the
# compiler's stderr, so a deprecated program still builds and runs normally;
# this fixture pins that runtime behavior (its stdout). The warning itself and
# its message variant are covered exhaustively by the sema unit tests.

@deprecated
def old_free() -> int64:
    return 1

@deprecated("use shiny() instead")
def legacy_free() -> int64:
    return 2

struct Widget:
    int64 size

    @deprecated("use area()")
    def legacy_method(self) -> int64:
        return self.size

    def area(self) -> int64:
        return self.size * self.size

def c0_main():
    # Both call sites still resolve and run; deprecation does not change behavior.
    print(old_free())
    print(legacy_free())
    auto w = Widget(size=3)
    print(w.legacy_method())
    print(w.area())

# === case: builtin_fault_caught ===
# Golden fixture: a built-in fault (index-out-of-range) raised inside `try` is
# caught by `except` and execution continues (#383, D-0007 "built-in faults ...
# try/except handles them"). The out-of-range access unwinds through the same
# exception machinery as `raise` (`zap_panic`), so the handler binds the
# exception object (the message), `finally` runs, and control falls through past
# the try. Covers both the list and the string index paths.
def c1_main() -> int64:
    list[int64] xs = [10, 20, 30]
    try:
        print("before")
        auto v = xs[9]
        print(v)
    except Exception as e:
        print("caught list")
        print(e)
    finally:
        print("cleanup")
    str s = "hi"
    try:
        auto c = s[5]
        print("unreached")
    except Exception as e:
        print("caught str")
    print("after")
    return 0

# === case: callable_module_const ===
# Golden: a callable module-level `const` dispatches to its type's `__call__`
# (#1228, D-0047, #52). `MO(args)` where `MO` is a module global of a type that
# defines `__call__` desugars to `MO.__call__(args)` -- with an explicit
# argument, an omitted default argument (the dateutil `MO()` form), and a
# keyword argument -- while the plain-value use (`MO.day`) is unchanged.
struct Weekday:
    int64 day
    int64 occurrence

    def __call__(self, int64 n = 1) -> Weekday:
        return Weekday(self.day, n)

const Weekday MO = Weekday(0, 1)
const Weekday FR = Weekday(4, 1)

def c2_main():
    # Plain-value use is unchanged.
    print(MO.day)
    print(MO.occurrence)
    # Call with an explicit argument.
    auto last = MO(-1)
    print(last.day)
    print(last.occurrence)
    # Call relying on the default argument.
    auto dflt = FR()
    print(dflt.day)
    print(dflt.occurrence)
    # Keyword argument.
    auto kw = MO(n=2)
    print(kw.occurrence)

# === case: capability_dunder_intrinsic ===
# Golden: an explicit capability dunder (`__cmp__`/`__eq__`/`__hash__`, D-0139)
# called by name on a value of a type parameter bounded on a capability now
# lowers when the parameter is monomorphized to an INTRINSIC type — scalars,
# `char`, a tier-1 enum, `float`, `str`, `bytes` — emitting the same primitive the
# operator surface and the dict/set key path use (I#820). Previously this aborted
# at lowering (`ZAP6001: method call on a non-struct value`); the idiomatic
# operator form (`<`, `==`) already worked, so the two surfaces now agree.
enum Color:
    Red
    Green
    Blue


def cmp3[T: Comparable](T a, T b) -> int64:
    return a.__cmp__(b)


def eq[T: Equatable](T a, T b) -> bool:
    return a.__eq__(b)


def hsh[T: Hashable](T a) -> int64:
    return a.__hash__()


def c3_main():
    # __cmp__ three-way (-1 / 0 / +1) on an int.
    print(cmp3[int64](1, 2))  # -1
    print(cmp3[int64](2, 2))  # 0
    print(cmp3[int64](5, 2))  # 1

    # __cmp__ on a float and on str/bytes (lexicographic).
    print(cmp3[float64](1.0, 2.0))  # -1
    print(cmp3[str]("a", "b"))  # -1
    print(cmp3[str]("b", "a"))  # 1

    # __cmp__ on a tier-1 enum (by backing value: Red=0 < Green=1).
    print(cmp3[Color](Color.Red, Color.Green))  # -1
    print(cmp3[Color](Color.Blue, Color.Blue))  # 0

    # __eq__ on int, char, bytes.
    print(eq[int64](5, 5))  # True
    print(eq[int64](5, 6))  # False
    str s = "aba"
    print(eq[char](s[0], s[2]))  # 'a' == 'a' -> True
    print(eq[char](s[0], s[1]))  # 'a' == 'b' -> False
    print(eq[bytes](b"x", b"x"))  # True

    # __hash__ is stable: equal values hash equal (the hash word itself is
    # unspecified, so compare two hashes rather than print one).
    print(hsh[int64](42) == hsh[int64](42))  # True
    print(hsh[str]("k") == hsh[str]("k"))  # True
    print(hsh[Color](Color.Green) == hsh[Color](Color.Green))  # True

    # __cmp__ agrees with the operator surface for the same operands.
    print((cmp3[int64](3, 7) < 0) == (3 < 7))  # True

# === case: construct_zero_set ===
# E4 (#1429/#1490): runtime proof that `reflect.construct(T)` zero-constructs the
# widened field-kind set. #1454's v1 zeroed only scalar / str / bytes fields and
# errored cleanly for anything else; #1490 widens the zero set to a nested struct,
# an `Optional[T]`, a `list` / `dict` / `set`, and a tuple.
#
# A `@derivable` generator with a `Self` return (#1455) zero-constructs a `Wide`
# and `main` reads each field back with a concrete accessor — no DOM / dict lookup,
# so the readback is independent of the codec shadows. The expected output pins the
# zeros: an integer `0`, a zero-valued nested struct (`0` and the empty string),
# empty collections (`len == 0` for the list, dict and set), and an empty optional
# (`None`). This is the end-to-end gate for Layer 1 of #1490.

@derivable(Make)
def _derive_make[T]() -> T:
    return reflect.construct(T)

interface Make:
    def make() -> Self

@derive(Eq, Hash)
struct Inner:
    int64 a
    str s

@derive(Make)
struct Wide:
    int64 n
    Inner inner
    Optional[int64] opt
    list[int64] xs
    dict[str, int64] m
    set[int64] st
    (int64, str) pair

def c4_main():
    auto z = Wide.make()
    # scalar zero
    print(z.n)
    # nested struct zero-constructed (recursion): its own fields are zeroed
    # (the str field's length, to keep every line an unambiguous token)
    print(z.inner.a)
    print(len(z.inner.s))
    # collections start empty
    print(len(z.xs))
    print(len(z.m))
    print(len(z.st))
    # tuple element zeros (int element, then the str element's length)
    print(z.pair[0])
    print(len(z.pair[1]))
    # optional starts as the empty optional
    match z.opt:
        case Optional.None:
            print("none")
        case Optional.Some(v):
            print(v)

# === case: conversions ===
# ticket #285 / #282: str/int/float/bool/format conversion builtins. str() is
# used to render bools/floats deterministically (print's own float/bool
# rendering is a separate concern).
def c5_main():
    print(str(42))
    print(str(-7))
    print(str(3.5))
    print(str(True))
    print(str(False))
    print(str("hi"))
    print(int("42"))
    print(int("  -7 "))
    print(str(float("3.14")))
    print(str(float("  2.5 ")))
    print(str(bool(0)))
    print(str(bool(42)))
    print(str(bool("")))
    print(str(bool("x")))
    print(format(255, "x"))
    print(format(255, "08b"))
    print(format(3.14159, ".2f"))
    print(format(42, "+d"))

# === case: ctor_elem_identity ===
# Golden fixture: list/set/tuple(iterable) preserve bool/char element identity
# (#1513). Iterating a `list[bool]`/`list[char]` source through the general
# D-0048 protocol yielded the element's physical `i64` storage word, so the
# `X(iterable)` constructors re-derived an `int` element and the result rendered
# `1`/`0` (or the decimal codepoint) instead of `True`/`False` (or a quoted
# char). Narrowing the yielded word back to its logical `bool`/`char` at the
# protocol chokepoint fixes the constructors, comprehensions, and splats
# uniformly (a direct `[..]` literal always kept the identity). Char literals
# come from `chr()`/`char()`/string indexing — `'a'` is a `str` — so the char
# sources here are genuine `list[char]`s. Set/dict iteration order is unspecified
# (#1066), so the set cases use single-element reprs (deterministic) or `len`;
# the ordered list/tuple cases assert full reprs.
def c6_main():
    # bool elements through list() / tuple() — the source is a list[bool]
    print(list([True, False, True]))  # [True, False, True]
    print(tuple([True, False]))  # (True, False)
    print(tuple([True]))  # (True,)  single-element trailing comma

    # char elements through list() / tuple() — genuine list[char] sources
    list[char] cs = [chr(97), chr(98), chr(99)]
    print(list(cs))  # ['a', 'b', 'c']
    print(tuple(cs))  # ('a', 'b', 'c')
    auto s = "xy"
    list[char] cs2 = [s[0], s[1]]
    print(tuple(cs2))  # ('x', 'y')
    print(tuple([char(109)]))  # ('m',)  single-element char tuple

    # str elements (Elem::Ptr) are unaffected but covered for completeness
    print(list(["a", "bb"]))  # ['a', 'bb']
    print(tuple(["p", "q"]))  # ('p', 'q')

    # set() — single-element reprs are deterministic; dedup by value via len
    print(set([True]))  # {True}
    print(set([chr(122)]))  # {'z'}
    print(len(set([True, False, True])))  # 2

    # empty constructors keep their Python-exact forms
    print(list([]))  # []
    print(tuple([]))  # ()

    # the same protocol backs comprehensions and splats, so they preserve it too
    print([b for b in [True, False]])  # [True, False]
    print([c for c in cs])  # ['a', 'b', 'c']
    auto flags = [True, False]
    print([*flags, True])  # [True, False, True]
    print([False, *flags])  # [False, True, False]

# === case: default_arg_per_call ===
# Defaults are evaluated per call (D-0038): a mutable default like `[]` is a
# fresh value each call, so it never accumulates across calls the way Python's
# evaluate-once-at-def default does. An explicitly passed list keeps reference
# semantics (D-0023), so the callee's append is visible to the caller.

def app(int64 x, list[int64] acc = []) -> int64:
    acc.append(x)
    return len(acc)

def c7_main():
    print(app(1))  # 1  (fresh [])
    print(app(2))  # 1  (fresh [] again — not 2)
    print(app(3))  # 1  (still fresh)
    auto shared = [10, 20]
    print(app(99, shared))  # 3  (explicit list appended)
    print(len(shared))  # 3  (caller's list was mutated — reference type)

# === case: default_keyword_args ===
# Default arguments (D-0038) and keyword-argument reordering honored by codegen
# (I#298). Before the fix, any call that omitted a defaulted parameter or passed
# keyword arguments out of declaration order emitted an invalid LLVM module;
# only a fully-positional, in-declaration-order call worked. Each `print` below
# exercises one assembly path.

def f(str a, str b = "B", int64 c = 3) -> str:
    return a + b + str(c)

# No defaults: proves keyword matching/reordering independent of defaults.
def g(str a, str b, int64 c) -> str:
    return a + b + str(c)

def c8_main():
    # --- still-working baselines: every parameter, in declaration order ------
    print(f("x", "Y", 9))  # xY9  (all positional)
    print(f(a="x", b="Y", c=9))  # xY9  (all by-name, in order)

    # --- omitted defaults ----------------------------------------------------
    print(f("x"))  # xB3  (both defaults)
    print(f("x", "Y"))  # xY3  (trailing default)

    # --- keyword fill skipping a middle default ------------------------------
    print(f("x", c=9))  # xB9  (b defaulted, c by name)
    print(f(a="z", c=5))  # zB5  (a by name, b defaulted, c by name)

    # --- out-of-order keywords, no defaults ----------------------------------
    print(g("x", c=9, b="Y"))  # xY9  (positional a, then c, b by name)
    print(g(c=9, a="x", b="Y"))  # xY9  (all by-name, fully scrambled)

    # --- compose: positional + out-of-order keyword + omitted default --------
    print(f("x", c=7))  # xB7

# === case: field_decorators ===
# Golden fixture: built-in field decorators (#472, D-0101).
#
# `@default(expr)` supplies a per-instance construction-time default for an
# omitted field (reusing the literal-default machinery, #461). `@validate(...)`
# and `@range(...)` generate a `{Struct}____validate__` guard that runs after
# every field is set and raises a catchable `ValueError` (D-0007) on a
# violation. `zap expand` shows the generated validator.

struct Account:
    @default(100)
    int64 balance
    @validate(max_len=8)
    str name
    @range(min=0, max=120)
    int64 age

def c9_main():
    # The omitted `@default` field is initialized to its default.
    auto a = Account(name="ada", age=30)
    print(a.balance)
    print(a.name)
    print(a.age)

    # A name longer than max_len raises at construction; `except` catches it.
    try:
        auto bad = Account(name="verylongname", age=10)
        print(bad.name)
    except ValueError:
        print("name too long")

    # An out-of-range age likewise raises a catchable ValueError.
    try:
        auto old = Account(name="bob", age=200)
        print(old.age)
    except ValueError:
        print("age out of range")

# === case: field_reassign_value_struct_box_1446 ===
# Golden fixture: reassigning a *returned* `value struct` to an ALREADY-EXISTING
# aggregate field (`obj.field = f()`) must keep a valid value after the assigning
# frame returns (zaplang-io/zap#1446).
#
# This is the one field-store site #1400 (PR #1408) did NOT cover: #1400 boxed
# value structs stored during construction (`Struct(field=f())`), into tagged
# enum-variant payloads, and the `#1262` `Optional.Some` auto-wrap, but the
# field-ASSIGNMENT statement arm (`crates/ir/src/lower/stmts.rs`) still used the
# lvalue-only `copy_if_value`. A returned (non-lvalue) inline-eligible value
# struct is physically a register/`sret` STACK spill (D-0051); storing that
# spill's pointer straight into an existing field left the field dangling once
# the producer's frame returned, so a later read came back corrupted. The fix
# routes the field-assignment arm through the same `copy_field_value` chokepoint,
# boxing the value struct onto the heap.
#
# This fixture drives the reported shape end to end (a method caching a returned
# `DateTime` seed) plus a general, non-datetime value struct via both a method
# and a free function, with an overwrite and a GC-churning allocation between the
# store and the read, so a regression cannot silently reintroduce the dangling
# store.


# --- The issue's exact repro: a cursor caching a returned DateTime seed. ---
# `emit` caches `self.seed = self._make_seed()` on the first call, then reads it
# back on later calls to produce additional times on the same day. Before the
# fix the second emit read a corrupted `0000-00-00T02:00:00`.
struct _ProbeCursor:
    DateTime seed
    int64 index = 0

    def _make_seed(self) -> DateTime:
        return datetime.combine(datetime.date(2024, 1, 31), datetime.time(0, 0, 0))

    def emit(self) -> DateTime:
        if self.index == 0:
            self.seed = self._make_seed()
        self.index += 1
        return datetime.replace(self.seed, hour=self.index, nanosecond=0)


# --- A general (non-datetime) inline-eligible value struct. ---
value struct Seed:
    str tag
    int64 n


# A method caches a returned Seed in a field, then reads it back after a later
# allocation (a GC safepoint) — the general twin of the DateTime cursor.
struct GenCursor:
    Seed seed
    int64 index = 0

    def fresh(self) -> Seed:
        return Seed(tag="gen", n=100 + self.index)

    def advance(self):
        self.seed = self.fresh()
        self.index += 1


# A free function (not a method) returning a value struct by value.
def remake(str tag, int64 n) -> Seed:
    return Seed(tag=tag, n=n)


# Force heap churn / a GC safepoint so a dangling field would be reused/zeroed
# before the read — returns a running sum so the work is not optimized away.
def churn() -> int64:
    int64 acc = 0
    auto xs = [0]
    for i in range(0, 256):
        xs.append(i)
        acc = acc + xs[len(xs) - 1]
    return acc


struct Holder:
    Seed slot


def c10_main():
    # === The reported DateTime cursor ===
    auto cursor = _ProbeCursor(datetime.from_timestamp(0))
    auto first = cursor.emit()
    print(datetime.isoformat(first))  # 2024-01-31T01:00:00
    auto second = cursor.emit()
    print(datetime.isoformat(second))  # 2024-01-31T02:00:00

    # === General value struct cached by a method, read after allocation ===
    auto gc = GenCursor(Seed(tag="init", n=0))
    gc.advance()
    auto churned = churn()
    # The field must still own a valid Seed after `advance` returned and after a
    # GC-churning allocation — not a dangling stack spill.
    print(gc.seed.tag)  # gen
    print(gc.seed.n)  # 100
    print(churned)  # 32640

    # A second advance produces an independent Seed; the first is fully replaced.
    gc.advance()
    print(gc.seed.tag)  # gen
    print(gc.seed.n)  # 101

    # === Free-function result reassigned to an existing field, with overwrite ===
    auto holder = Holder(remake("start", -1))
    holder.slot = remake("alpha", 11)
    print(holder.slot.tag)  # alpha
    print(holder.slot.n)  # 11

    # Overwrite the field; the NEW value must be intact across a GC safepoint.
    holder.slot = remake("omega", 22)
    auto more = churn()
    print(holder.slot.tag)  # omega
    print(holder.slot.n)  # 22
    print(more)  # 32640

# === case: hash_crc32c ===
# Golden fixture: the portable `hash.crc32c` wrapper (I#139 Tier 2, #962, D-0199).
# A software CRC32C (Castagnoli) that runs on every target with no arch import,
# bit-identical to the hardware path. Checked against known vectors: the empty
# string is 0 (init 0xFFFFFFFF XOR final 0xFFFFFFFF), and "123456789" is the
# canonical CRC32C/iSCSI check value 0xE3069283 = 3808858755. Accepts str or
# bytes (same ZapStr layout). `crc32c` is Castagnoli — never the ISO/zlib CRC32.
#
# The 32-bit checksum is widened to int64 and masked to its low 32 bits
# (`& 0xFFFFFFFF`) before comparison against the plain int64 check value.
def crc(bytes data) -> int64:
    return int64(hash.crc32c(data)) & 4294967295

def crcs(str data) -> int64:
    return int64(hash.crc32c(data)) & 4294967295

def c11_main():
    print(crcs("") == 0)
    print(crcs("123456789") == 3808858755)
    print(crc(b"123456789") == 3808858755)

# === case: hash_dunder ===
# Golden (#1064): the user-callable `__hash__()` on CONCRETE intrinsic receivers
# (str/bytes/int/bool/char/float) and the `hash_combine(acc, h)` builtin. The
# str/bytes hash is now seeded per process (wyhash), so this fixture prints only
# SEED-INDEPENDENT facts: booleans comparing hashes WITHIN a run, the seed-free
# scalar hashes (splitmix64), and that a hand-written struct `__hash__` built from
# field `__hash__()`s + `hash_combine` reproduces the `@derive(Hash)` fold
# bit-for-bit and behaves identically as a dict key. Raw str-hash VALUES are
# pinned under a fixed seed in hash_wyhash_seed{1,2}.zap.


# `@derive(Hash, Eq)` folds field hashes with a 0-seeded accumulator in
# declaration order (D-0047). A str field stays usable as a key under the new
# wyhash str hash.
@derive(Hash, Eq)
struct Derived:
    str name
    int64 age


# The same two fields, hand-hashed exactly the way the derive fold does: seed the
# accumulator at 0, then mix each field's own `__hash__()` with `hash_combine`, in
# declaration order. This MUST reproduce `Derived`'s derived hash bit-for-bit, so
# the two compare equal for equal field values (regardless of the process seed).
struct Hand:
    str name
    int64 age

    def __hash__(self) -> int64:
        auto h = hash_combine(0, self.name.__hash__())
        h = hash_combine(h, self.age.__hash__())
        return h

    def __eq__(self, Hand other) -> bool:
        return self.name == other.name and self.age == other.age


def c12_main():
    # --- str.__hash__(): equal strings hash equal within a run ---
    print("abc".__hash__() == "abc".__hash__())  # True
    auto built = "a" + "bc"
    print(built.__hash__() == "abc".__hash__())  # True  (equal bytes -> equal hash)
    print("abc".__hash__() == "abd".__hash__())  # False (distinct bytes)
    print("".__hash__() == "".__hash__())  # True  (empty string)
    # A str and the bytes with the same bytes hash equal (shared ZapStr repr).
    auto raw = b"abc"
    print(raw.__hash__() == "abc".__hash__())  # True

    # --- scalar __hash__() is unseeded (splitmix64): deterministic raw values ---
    auto five = 5
    print(five.__hash__())  # 7134611160154358618
    auto flag = True
    # `bool` is an i1; coercing to i64 for hashing zero-extends `True` to 1
    # (#1344 — it used to sign-extend to -1), so this is zap_hash_i64(1) and
    # `hash(True) == hash(1)`, as in Python.
    print(flag.__hash__())  # -7995527694508729151
    auto ch = chr(97)  # the char 'a' (codepoint 97)
    print(ch.__hash__())  # 5718913436695043505
    # float __hash__: value-equal floats hash equal; distinct differ (#803 word).
    auto f1 = 3.5
    auto f2 = 3.6
    print(f1.__hash__() == f1.__hash__())  # True
    print(f1.__hash__() == f2.__hash__())  # False

    # --- hash_combine: deterministic and order-sensitive ---
    print(hash_combine(1, 2) == hash_combine(1, 2))  # True
    print(hash_combine(1, 2) == hash_combine(2, 1))  # False

    # --- hand-written struct __hash__ == @derive(Hash), bit-for-bit ---
    auto d1 = Derived("alice", 30)
    auto h1 = Hand("alice", 30)
    print(d1.__hash__() == h1.__hash__())  # True
    auto d2 = Derived("bob", 7)
    auto h2 = Hand("bob", 7)
    print(d2.__hash__() == h2.__hash__())  # True

    # Both usable as dict keys, behaving identically (str field in the key).
    dict[Derived, int64] md = {}
    md[Derived("alice", 30)] = 1
    md[Derived("bob", 7)] = 2
    print(md[Derived("alice", 30)])  # 1
    print(len(md))  # 2
    dict[Hand, int64] mh = {}
    mh[Hand("alice", 30)] = 1
    mh[Hand("bob", 7)] = 2
    print(mh[Hand("alice", 30)])  # 1
    print(len(mh))  # 2

# === case: id_identity_2192 ===
# `id(x)` object identity (#2192): the stable integer identity of a reference
# object. The locked guarantee is `a is b` iff `id(a) == id(b)`, with a unique
# identity per simultaneously-live object. This fixture pins the *relations*
# only — never an id value or any heap/address detail, which are not stable
# across runs or GC backends.
def c13_main():
    auto a = [1, 2, 3]
    auto b = a
    auto c = [1, 2, 3]
    # Two bindings to the SAME object: equal id, and `is` true.
    print(id(a) == id(b))
    print(a is b)
    # Two DISTINCT objects of equal value: different id, and `is` false.
    print(id(a) == id(c))
    print(a is c)
    # `id` agrees with `is` on every pair (the locked equivalence).
    print((id(a) == id(b)) == (a is b))
    print((id(a) == id(c)) == (a is c))
    # A reference object's identity is a positive integer (nonzero token).
    print(id(a) > 0)
    print(id(c) > 0)

# === case: id_unique_many_2192 ===
# `id(x)` is unique among simultaneously-live objects (#2192): the collision-
# redraw at first assignment guarantees no two live objects share an identity,
# which is what makes `a is b` iff `id(a) == id(b)` hold. Build many distinct
# live objects, gather their ids into a set, and assert the set size equals the
# object count. Deterministic: only counts are printed.
def c14_main():
    list[list[int64]] objs = []
    for i in range(0, 2000):
        objs.append([i])
    set[int64] ids = set[int64]()
    for o in objs:
        ids.add(id(o))
    print(len(objs))
    print(len(ids))
    print(len(objs) == len(ids))

# === case: is_identity ===
# Golden fixture: `is` / `is not` identity operators (#611, D18).
#
# `is` tests reference identity (same allocation), distinct from `==` (value /
# `__eq__` equality). `x is None` / `x is not None` is the empty-variant / null
# check, consistent with `.is_none()` and `match case Optional.None`. `is`/`is
# not` chain like the other comparison operators (I#386).

# A reference struct with value equality (`__eq__`), so the fixture can show
# that two DISTINCT allocations with equal fields are `==`-equal but NOT
# `is`-equal — the defining difference between the two operators.
struct Box:
    int64 v

    def __eq__(self, Box other) -> bool:
        return self.v == other.v

def c15_main():
    # --- reference-struct identity: same allocation vs distinct ---
    Box a = Box(v=1)
    Box b = a  # same allocation as a
    Box c = Box(v=1)  # distinct allocation, equal field
    print(str(a is b))  # True  (same object)
    print(str(a is c))  # False (distinct objects)
    print(str(a is not c))  # True
    print(str(a == c))  # True  (value equality via __eq__)
    print(str(a is a))  # True

    # --- reference struct nullability: `is None` is the null check ---
    Box n = None
    print(str(n is None))  # True
    print(str(n is not None))  # False
    print(str(a is None))  # False
    print(str(a is not None))  # True

    # --- Optional[int64] (tagged layout): empty-variant check ---
    Optional[int64] some = Optional.Some(5)
    Optional[int64] non = None
    print(str(some is None))  # False
    print(str(some is not None))  # True
    print(str(non is None))  # True
    print(str(non is not None))  # False

    # --- Optional[str] (niche layout): empty-variant check ---
    Optional[str] s = Optional.Some("hi")
    Optional[str] t = None
    print(str(s is not None))  # True
    print(str(t is None))  # True

    # --- `None is None` folds to a constant ---
    print(str(None is None))  # True
    print(str(None is not None))  # False

    # --- chained identity: `a is b is a` is (a is b) and (b is a) ---
    print(str(a is b is a))  # True  (all the same object)
    print(str(a is b is c))  # False (b is c is False)

    print("done")

# === case: kwargs_param ===
# Golden fixture: `**kwargs` keyword-collector parameter (#601). A trailing
# `V **name` parameter collects any extra keyword arguments into a homogeneous
# `dict[str, V]` (V is the declared value type), mirroring how a `TYPE... name`
# variadic collects extra positionals into a `list`. The body treats it as an
# ordinary dict: `len`, `.keys()`, and indexing all work. Summing the collected
# values is order-independent, so the golden does not depend on dict iteration
# order.
def tally(int64 base, int64 **counts) -> int64:
    auto total = base
    for k in counts.keys():
        total = total + counts[k]
    return total


def ntags(str prefix, str **tags) -> int64:
    print(prefix)
    return len(tags)


def c16_main():
    print(tally(0))
    print(tally(100))
    print(tally(0, a=1, b=2, c=3))
    print(tally(10, x=5, y=5))
    print(ntags("p"))
    print(ntags("q", one="1", two="2"))

# === case: method_self_return ===
# #1455: a method whose declared return type is `Self` is typed as the enclosing
# type at the call site, so its result can be used — field-accessed, chained —
# like any value of that type. Before the fix the `Self` return resolved to a
# non-struct in codegen, so a field access on the result failed with
# `error[ZAP6001]: field access on a non-struct value`. Covers a hand-written
# method returning `Self` (bare and chained) and a `Self`-typed parameter.
struct P:
    int64 x
    int64 y

    def clone(self) -> Self:
        return self

    def max_x(self, Self other) -> Self:
        if other.x > self.x:
            return other
        return self

def c17_main():
    auto p = P(3, 4)
    auto q = p.clone()
    print(q.x)
    print(q.y)
    # chained: the result of a `Self`-returning method is itself usable.
    print(p.clone().x)
    # a `Self`-typed parameter resolves too.
    auto r = P(9, 0)
    print(p.max_x(r).x)

# === case: multi_import ===
# Golden fixture: the comma-list multi-import form (I#70, D-0052):
# `import a, b` desugars to one import per module, so both stdlib modules are
# imported and usable from a single statement. `random` is seeded so the draw
# is deterministic across platforms and both collectors.

def c18_main():
    random.seed(42)
    print(int64(math.sqrt(144.0)))  # 12
    print(int64(math.pow(2.0, 5.0)))  # 32
    int64 r = random.randint(1, 6)  # seeded -> in [1, 6]
    if r >= 1 and r <= 6:
        print(1)
    else:
        print(0)

# === case: none_access_caught ===
# Golden fixture (#1489 Epic, #1493): a field READ on a null (non-`Optional`)
# reference raises a catchable, located `NullReferenceError` (#1492) instead of a
# SIGSEGV. It is caught by its own name and by `except Exception`, but NOT by an
# unrelated clause; `finally` still runs; a non-null receiver reads normally. The
# located message itself (with the source line) is pinned by the matching
# `none_access_uncaught` stderr golden — here we assert catch behaviour, which is
# deterministic regardless of the build path's file name.
struct Point:
    int64 x
    int64 y

def c19_main() -> int64:
    # Caught by its own type; `finally` runs; control falls through.
    Point p = None
    try:
        print("before")
        auto v = p.x
        print(v)
    except NullReferenceError:
        print("caught NullReferenceError")
    finally:
        print("cleanup")

    # Also catchable as its `Exception` base (flat placement, #1492).
    Point q = None
    try:
        auto w = q.x
        print(w)
    except Exception:
        print("caught as Exception")

    # NOT caught by an unrelated clause: the inner `except ValueError` is skipped
    # and the null deref propagates to the enclosing `except NullReferenceError`.
    Point r = None
    try:
        try:
            auto z = r.x
            print(z)
        except ValueError:
            print("WRONG: valueerror caught null deref")
    except NullReferenceError:
        print("propagated past ValueError")

    # A non-null receiver is read normally.
    Point s = Point(x=3, y=4)
    print(s.x)
    print("after")
    return 0

# === case: nullable_str_none ===
# Golden fixture (#1179): nullable `str` parameters honour `is None` / `== None`
# per D-0014. A reference-typed value (`str`, `bytes`, a collection) can hold
# `None`, so the null check is a real runtime test — distinguishing an omitted
# or explicit `None` argument from an empty or nonempty string — not a folded
# constant. `== None` / `!= None` behave identically to `is None` / `is not
# None` (SPEC §5). Ordinary value comparison of two strings (`==`) is unchanged.


def choose(str name = None) -> str:
    if name is None:
        return "local"
    return name


def describe(str name = None) -> str:
    # `== None` is the same null check as `is None` (SPEC §5).
    if name == None:
        return "none"
    if name == "":
        return "empty"
    return name


def c20_main():
    # The #1179 repro: omitted / explicit None / empty / nonempty are distinct.
    print(choose())  # local
    print(choose(None))  # local
    print(choose(""))  # (empty line)
    print(choose("UTC"))  # UTC

    print(describe())  # none
    print(describe(None))  # none
    print(describe(""))  # empty
    print(describe("UTC"))  # UTC

    # Direct null checks on a nullable `str`.
    str present = "x"
    str absent = None
    print(str(present is None))  # False
    print(str(present is not None))  # True
    print(str(absent is None))  # True
    print(str(absent == None))  # True
    print(str(absent != None))  # False

    # `bytes` is nullable too (D-0014).
    bytes bz = None
    print(str(bz is None))  # True

    # A nullable collection distinguishes null from an allocated value.
    list[int64] xs = None
    list[int64] ys = [1, 2]
    print(str(xs is None))  # True
    print(str(ys is None))  # False

    # Ordinary value comparison of two distinct, equal strings is unchanged.
    str a = "hi"
    str b = "hi"
    print(str(a == b))  # True

    print("done")

# === case: reflected_generic_operator ===
# Golden: generic operator dunders dispatch through operator syntax (#1227,
# D-0047, #1180). A generic reflected dunder (`def __radd__[T]`) resolves
# through `a + b` operator syntax, instantiated with the concrete left-operand
# type -- covered for both a `Date` and a `DateTime` left operand and for both
# `__radd__` and `__rsub__`. A generic FORWARD dunder dispatches too. A
# non-generic reflected dunder and left-forward-wins precedence are preserved.

# Reflected generic dunder: returns the left operand unchanged (identity), so
# the result is the concrete left-operand type `T` (Date or DateTime).
struct Shift:
    int64 days

    def __radd__[T](self, T dt) -> T:
        return dt

    def __rsub__[T](self, T dt) -> T:
        return dt

# Forward generic dunder on the left operand.
struct Counter:
    int64 n

    def __add__[T](self, T other) -> int64:
        return self.n

# Non-generic reflected dunder: must still dispatch via operator syntax.
struct Scale:
    int64 k

    def __rmul__(self, int64 x) -> int64:
        return x * self.k

# Non-generic forward dunder: `Money + Money` dispatches forward (left wins).
struct Money:
    int64 cents

    def __add__(self, Money other) -> int64:
        return self.cents + other.cents

def c21_main():
    auto d = datetime.date(2024, 3, 14)
    auto ts = datetime.parse("2024-03-14T09:30:00")
    # Reflected generic: two distinct left-operand types, two operators.
    auto a = d + Shift(1)
    auto b = ts + Shift(2)
    auto c = d - Shift(3)
    auto e = ts - Shift(4)
    assert a.day == d.day
    assert b.day == ts.day
    assert c.day == d.day
    assert e.day == ts.day
    # Forward generic dunder, instantiated per argument type.
    print(Counter(7) + "x")
    print(Counter(7) + 99)
    # Non-generic reflected dunder preserved.
    print(3 * Scale(10))
    # Left-forward-wins precedence preserved.
    print(Money(150) + Money(50))
    print("ok")

# === case: sema_infer_optional ===
# Monomorphization pins a generic argument from sema's inferred type when its
# own best-effort inferer cannot (#1167, epic #1169): a module constant
# (`math.inf`, #1162) and built-in call returns (`len`, `str.upper`, `list.pop`,
# #1132) all previously failed with ZAP6001. This pins the value round-trips
# through unwrap(), proving the inferred instance is the right one end-to-end.

def c22_main():
    list[int64] xs = [1, 2, 3]
    print(Optional.Some(len(xs)).unwrap())  # 3  (built-in free call -> int64)
    print(Optional.Some("hi".upper()).unwrap())  # HI  (built-in method -> str)
    print(Optional.Some(xs.pop()).unwrap())  # 3  (built-in method -> int64)
    print(Optional.Some(math.inf).is_some())  # True  (module constant -> float64)

# === case: shareable_reflect ===
# @shareable reflection (#664, D-0113). The concurrency-safety marker is
# reflectable just like any other annotation: `reflect_has(T, "shareable")` is
# true for a user `struct` the author marked `@shareable` (via the runtime
# reflection registry), true for the built-in concurrency primitives and
# concurrent collections that carry the marker implicitly (a compile-time fold,
# so they need no registry entry), and false for an unmarked type or an absent
# marker. Mirrors the query style of `decorators.zap` / `fn_decorator_reflect.zap`.

@shareable
struct SafeBox:
    int64 n

struct PlainBox:
    int64 n

def c23_main():
    if reflect_has("SafeBox", "shareable"):
        print("SafeBox shareable")
    if not reflect_has("PlainBox", "shareable"):
        print("PlainBox not shareable")
    if reflect_has("Atomic", "shareable"):
        print("Atomic shareable")
    if reflect_has("Mutex", "shareable"):
        print("Mutex shareable")
    if reflect_has("Counter", "shareable"):
        print("Counter shareable")
    if not reflect_has("SafeBox", "nonexistent"):
        print("SafeBox no nonexistent")

# === case: struct_field_name ===
# Golden fixture: a struct field literally named `name` (I#141). Lowering used
# to reserve `.name` for the enum `.name` op (D-0018); the receiver type now
# decides, so a struct with a `name` field reads/writes it as a plain field.
struct Person:
    str name
    int64 age

struct Team:
    Person lead
    str name

def c24_main():
    auto p = Person(name="Ada", age=36)
    print(p.name)  # Ada
    p.name = "Grace"
    print(p.name)  # Grace
    print(p.age)  # 36

    # Nested: a struct whose field is `name`, reached through another struct.
    auto t = Team(lead=Person(name="Linus", age=54), name="core")
    print(t.name)  # core
    print(t.lead.name)  # Linus
    t.lead.name = "Guido"
    print(t.lead.name)  # Guido

# === case: user_generic_capability_bounds ===
# Golden: user-defined generic containers with capability bounds (D-0139/I#811).
#
# A user generic container declares a capability bound (`Equatable`/`Hashable`/
# `Comparable`) on a type parameter exactly as the built-in containers do, closing
# the loop so the capability model is uniform across built-in and user containers.
# The bound is enforced at each concrete instantiation (a non-satisfying argument
# is a compile error, exercised in the mono unit tests); here we confirm the
# accepted shapes LOWER AND RUN:
#   * `Comparable` with a scalar key — the body uses `<` on the bound parameter,
#     which lowers per concrete instance (static dispatch, no vtable);
#   * `Comparable` with a value-struct key that `@derive(Ord)`s;
#   * `Hashable` with a scalar element — the body uses `==`;
#   * the user container itself (a value struct, so it auto-derives Eq+Hash from
#     its fields, #808) used as a KEY of a built-in `dict`, demonstrating the two
#     container kinds compose under one capability model.
# GC is unaffected: the heap `str`/struct fields are traced by the existing
# per-struct descriptors — capability bounds add no runtime mechanism.

@derive(Eq, Ord)
value struct Key:
    int64 id


value struct Pair[K: Comparable, V]:
    K key
    V val

    def less(self, K other) -> bool:
        return self.key < other

    def get(self) -> V:
        return self.val


value struct Bag[E: Hashable]:
    E first

    def same(self, E other) -> bool:
        return self.first == other


def c25_main():
    # Comparable bound, scalar key: `<` lowers to an integer compare.
    Pair[int64, str] p = Pair[int64, str](key=5, val="five")
    print(p.get())  # five
    print(p.less(9))  # True
    print(p.less(1))  # False

    # Comparable bound, value-struct key deriving Ord.
    Pair[Key, str] pk = Pair[Key, str](key=Key(id=2), val="k2")
    print(pk.get())  # k2

    # Hashable bound, scalar element: `==` lowers to a string compare.
    Bag[str] b = Bag[str](first="x")
    print(b.same("x"))  # True
    print(b.same("y"))  # False

    # Uniformity: the user container auto-derives Eq+Hash (#808) and so is itself
    # a valid KEY of a built-in dict — equal instances collide to one slot.
    dict[Pair[int64, str], int64] d = {}
    d[Pair[int64, str](key=1, val="a")] = 7
    print(d[Pair[int64, str](key=1, val="a")])  # 7
    print(len(d))  # 1

def main():
    print("== case: builtin_deprecated ==")
    c0_main()
    print("== case: builtin_fault_caught ==")
    c1_main()
    print("== case: callable_module_const ==")
    c2_main()
    print("== case: capability_dunder_intrinsic ==")
    c3_main()
    print("== case: construct_zero_set ==")
    c4_main()
    print("== case: conversions ==")
    c5_main()
    print("== case: ctor_elem_identity ==")
    c6_main()
    print("== case: default_arg_per_call ==")
    c7_main()
    print("== case: default_keyword_args ==")
    c8_main()
    print("== case: field_decorators ==")
    c9_main()
    print("== case: field_reassign_value_struct_box_1446 ==")
    c10_main()
    print("== case: hash_crc32c ==")
    c11_main()
    print("== case: hash_dunder ==")
    c12_main()
    print("== case: id_identity_2192 ==")
    c13_main()
    print("== case: id_unique_many_2192 ==")
    c14_main()
    print("== case: is_identity ==")
    c15_main()
    print("== case: kwargs_param ==")
    c16_main()
    print("== case: method_self_return ==")
    c17_main()
    print("== case: multi_import ==")
    c18_main()
    print("== case: none_access_caught ==")
    c19_main()
    print("== case: nullable_str_none ==")
    c20_main()
    print("== case: reflected_generic_operator ==")
    c21_main()
    print("== case: sema_infer_optional ==")
    c22_main()
    print("== case: shareable_reflect ==")
    c23_main()
    print("== case: struct_field_name ==")
    c24_main()
    print("== case: user_generic_capability_bounds ==")
    c25_main()
