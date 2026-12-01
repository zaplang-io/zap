# Merged golden fixtures (zaplang-io/zap#2206 convention): 5 cases, one
# compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
#
# Regression for zaplang-io/zap#2234: codegen panicked (inkwell "expected
# PointerValue", `%field = load i1 ...`) compiling the prelude `Optional[T]`
# methods (`is_some`/`is_none`/`unwrap`/`unwrap_or`, each a `match self`) for a
# SCALAR payload (`bool`/`int64`/`float64`). Flow-narrowing (#2175) decided a use
# was narrowed from the span-keyed type table, which the built-in prelude shares
# with user source by raw byte offset (last-write-wins). A large enough user
# module put a non-`Optional` type at the exact span of a prelude method`s own
# `self`, so `self` was unwrapped to its scalar payload and the method body then
# GEPed a field out of that scalar. The whole-suite reproduction lived in the
# zaplang-io/redis `deadline_test`/`streams_completion_test`; this fixture pins
# the behaviour of every scalar-payload `Optional` method plus a real None-guard
# narrowing (which must STILL unwrap), so both directions stay correct.
#
# Pointer-payload `Optional[str]` is included as the contrast that never crashed
# (its payload is already a pointer), proving the methods are uniformly correct.

# === case: opt_bool ===
def c0_main():
    Optional[bool] s = Optional.Some(True)
    Optional[bool] n = None
    print(s.is_some())  # True
    print(s.is_none())  # False
    print(n.is_some())  # False
    print(n.is_none())  # True
    print(s.unwrap())  # True
    print(s.unwrap_or(False))  # True
    print(n.unwrap_or(False))  # False

# === case: opt_float ===
def c1_main():
    Optional[float64] s = Optional.Some(2.5)
    Optional[float64] n = None
    print(s.is_some())  # True
    print(n.is_none())  # True
    print(s.unwrap())  # 2.5
    print(n.unwrap_or(1.5))  # 1.5

# === case: opt_int ===
def c2_main():
    Optional[int64] s = Optional.Some(7)
    Optional[int64] n = None
    print(s.is_some())  # True
    print(n.is_some())  # False
    print(s.unwrap())  # 7
    print(n.unwrap_or(-1))  # -1

# === case: opt_narrow ===
def c3_pick(Optional[int64] a) -> int64:
    if a is not None:
        return a + 1
    return -1

def c3_main():
    print(c3_pick(Optional.Some(5)))  # 6
    print(c3_pick(None))  # -1

# === case: opt_str ===
def c4_main():
    Optional[str] s = Optional.Some("hi")
    Optional[str] n = None
    print(s.is_some())  # True
    print(n.is_none())  # True
    print(s.unwrap())  # hi
    print(n.unwrap_or("none"))  # none

def main():
    print("== case: opt_bool ==")
    c0_main()
    print("== case: opt_float ==")
    c1_main()
    print("== case: opt_int ==")
    c2_main()
    print("== case: opt_narrow ==")
    c3_main()
    print("== case: opt_str ==")
    c4_main()
