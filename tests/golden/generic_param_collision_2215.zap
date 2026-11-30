# Merged golden fixtures (zaplang-io/zap#2206 convention): 3 cases, one
# compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
#
# Regression for zaplang-io/zap#2215: a module-level user type named with a
# single letter that matches the type-parameter name of a prelude generic —
# `T` in `Atomic[T]` (pulled in transitively by `Optional`), `K`/`V` in
# `ConcurrentMap[K: Hashable, V]` — must stay an ordinary nominal type and must
# NOT shadow or collide with that generic's own parameter when the generic is
# instantiated in the same module. Before the fix each of these cases failed to
# compile with a bogus error naming a stdlib generic the program never mentions
# (`Atomic.add` expected `T`, `ConcurrentMap.put` expected `V`, or a spurious
# `operator '==' with operand type 'K'`).
#
# This file is deliberately a special case of the #2206 merge: the type names
# `T`/`K`/`V` are LOAD-BEARING (renaming them would erase the collision this
# fixture exists to catch), so they are kept literal and only each case's
# `opt`/`main` carry the per-case `cN_` prefix. The three cases pick distinct
# parameter letters (`V`/`K`/`T`) so all three live in one module at once, and
# cover both the `struct` and the `enum` user-type forms. Each case still
# constructs/uses its own user type, proving the type keeps its own identity
# while the `Optional[int64]` generic compiles and runs alongside it.

# === case: enum_v ===
enum V:
    A
    B


def c0_opt() -> Optional[int64]:
    return Optional.Some(100)


def c0_main():
    V x = V.B
    print(c0_opt().unwrap_or(0))  # 100
    print(x == V.B)  # True


# === case: struct_k ===
struct K:
    int64 id


def c1_opt() -> Optional[int64]:
    return Optional.Some(5)


def c1_main():
    K k = K(id=9)
    auto o = c1_opt()
    print(o.is_some())  # True
    print(o.unwrap_or(0) + k.id)  # 14


# === case: struct_t ===
struct T:
    int64 v


def c2_opt() -> Optional[int64]:
    return Optional.Some(41)


def c2_main():
    T t = T(v=1)
    auto o = c2_opt()
    print(o.is_some())  # True
    print(o.unwrap_or(-1) + t.v)  # 42


def main():
    print("== case: enum_v ==")
    c0_main()
    print("== case: struct_k ==")
    c1_main()
    print("== case: struct_t ==")
    c2_main()
