# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: generic_collection_ctor ===
# Golden fixture: collection constructors with a type-parameter element (#1013).
#
# `list[T]()` / `dict[K,V]()` / `set[T]()` inside a generic body — where no `[]`
# / `{}` literal can name the element type — must monomorphise to the concrete
# element type. Exercised across several instantiations (int64 + str for the
# list) to confirm each specialization builds the right collection.
def collect_list[T](T x, T y) -> int64:
    auto xs = list[T]()
    xs.append(x)
    xs.append(y)
    return len(xs)

def collect_dict[K, V](K k, V v) -> int64:
    auto d = dict[K, V]()
    d[k] = v
    return len(d)

def collect_set[T](T x, T y) -> int64:
    auto s = set[T]()
    s.add(x)
    s.add(y)
    return len(s)

def c0_main():
    print(collect_list[int64](1, 2))  # 2
    print(collect_list[str]("a", "b"))  # 2
    print(collect_dict[str, int64]("k", 9))  # 1
    print(collect_set[int64](3, 3))  # 1 (dedup)
    print(collect_set[int64](3, 4))  # 2

# === case: generic_enum_ctor ===
# #1402: a generic enum constructed with EXPLICIT type arguments and a variant
# path — `Box[int64].Full(9)`, the payload-free `Box[int64].Empty`, and the
# multi-field `Box[int64].Pair(3, 4)`. None of these variants mentions `T` in a
# payload, so inference cannot recover the instance; the explicit type argument
# is the only way to name it. This also exercises generic-enum `@derive`
# end-to-end: the derived `sum()` runs on each explicitly-constructed instance.
@derivable(Sum)
def _derive_sum[T](T value) -> int64:
    match value:
        case comptime v in reflect.type_info(T).variants as payload:
            int64 acc = 0
            comptime for f in v.fields:
                acc = acc + reflect.field(payload, comptime f.index)
            return acc
    return 0

interface Sum:
    def sum(self) -> int64

@derive(Sum)
enum Box[T]:
    Empty
    Full(int64 a)
    Pair(int64 a, int64 b)

def c1_main():
    print(Box[int64].Full(9).sum())
    print(Box[int64].Empty.sum())
    print(Box[int64].Pair(3, 4).sum())

# === case: generic_free_fn_callable_arg_1669 ===
# Golden fixture (#1669): a generic FREE function infers its type parameter from
# a bare callable reference — a named function passed directly, with no typed
# local binding to carry the signature. `wrap(greet)` pins
# `Inner = fn(Context, str) -> str` from the function value's own signature,
# returns it, and the result is called at its exact shape. Before the fix the
# monomorphizer saw the bare name as an untyped value and failed with ZAP6001
# ("cannot infer type argument 'Inner'").

struct Context:
    str name

def wrap[Inner](Inner previous) -> Inner:
    return previous

def greet(Context ctx, str who) -> str:
    return ctx.name + ":" + who

def c2_main():
    auto g = wrap(greet)
    print(g(Context(name="cmd"), "Ada"))

# === case: generic_method_homonym_get_1477 ===
# Regression for #1477: a user type's own `get` method must never be hijacked
# by the builtin `dict.get(key) -> Optional[V]` special-casing. That rewrite
# used the call's expected `Optional[..]` sink as a fallback value type, which
# latched onto ANY `.get` whose binding/return type was `Optional[..]` — even a
# user struct/enum with its own `get` — and forged a bogus `get$Optional$V`
# symbol that no method existed under, aborting IR lowering with
# `ZAP6001: no method 'get$Optional$bytes' on that value`. A generic homonym
# `Typed[T].get` is not required to trigger it; the expected-type context alone
# does. This exercises: the exact issue shape (generic `Typed[T].get` coexisting
# with a concrete `Client.get`, reached through a field receiver
# `lease.client.get`), a user struct `get` in both an `Optional[..]` binding and
# a `return` context, one- and two-argument forms, a user enum method named
# `get`, AND a genuine `dict.get` in the same program that must still specialize
# normally (pointer `bytes` and scalar `int64` payloads). Unblocks
# zaplang-io/memcached#9.


struct Typed[T]:
    T value

    def get(self, bytes key, Optional[T] default = None) -> Optional[T]:
        return default


struct Client:
    int64 unused

    def get(self, bytes key, Optional[bytes] default = None) -> Optional[bytes]:
        return default


struct Lease:
    Client client


struct Pool:
    Client client

    def get(self, bytes key, Optional[bytes] default = None) -> Optional[bytes]:
        auto lease = Lease(self.client)
        return lease.client.get(key, default)


enum Store:
    Empty
    Full(bytes v)

    def get(self, bytes key) -> Optional[bytes]:
        match self:
            case Store.Full(v):
                return Optional.Some(v)
            case Store.Empty:
                return None


# A free function whose declared return type supplies the `Optional[bytes]`
# context that used to forge the bad symbol.
def fetch(Client c) -> Optional[bytes]:
    return c.get(b"k", Optional.Some(b"ret"))


def c3_main():
    # The generic homonym is instantiated but must not poison concrete dispatch.
    auto typed = Typed[str]("present")
    auto ignored = typed.get(b"k")
    print(ignored.is_none())  # True

    # Field-receiver dispatch through `Pool.get` -> `Lease.client.get`: the
    # original reproducer. Two-arg form, result consumed by `.unwrap()`.
    auto pool = Pool(Client(0))
    print(pool.get(b"k", Optional.Some(b"fallback")).unwrap())  # b'fallback'

    # Two-arg user `get` bound to an explicit `Optional[bytes]` local.
    auto client = Client(0)
    Optional[bytes] bound = client.get(b"k", Optional.Some(b"bound"))
    print(bound.unwrap())  # b'bound'

    # One-arg user `get` bound to `Optional[bytes]` (defaulted `None`).
    Optional[bytes] one = client.get(b"k")
    print(one.is_none())  # True

    # Return-context user `get`.
    print(fetch(client).unwrap())  # b'ret'

    # A user enum method named `get`.
    auto full = Store.Full(b"stored")
    print(full.get(b"k").unwrap())  # b'stored'
    auto empty = Store.Empty
    print(empty.get(b"k").is_none())  # True

    # A genuine `dict.get` in the SAME program must still specialize — pointer
    # payload (bytes values) and scalar payload (int64 values), both the
    # one-arg `Optional` form and the two-arg plain-value form.
    dict[bytes, bytes] words = {}
    words[b"a"] = b"alpha"
    Optional[bytes] wa = words.get(b"a")
    print(wa.unwrap())  # b'alpha'
    print(words.get(b"z").is_none())  # True
    print(words.get(b"z", b"def"))  # b'def'

    dict[bytes, int64] counts = {}
    counts[b"a"] = 7
    Optional[int64] ca = counts.get(b"a")
    print(ca.unwrap())  # 7
    print(counts.get(b"z", -1))  # -1

def main():
    print("== case: generic_collection_ctor ==")
    c0_main()
    print("== case: generic_enum_ctor ==")
    c1_main()
    print("== case: generic_free_fn_callable_arg_1669 ==")
    c2_main()
    print("== case: generic_method_homonym_get_1477 ==")
    c3_main()
