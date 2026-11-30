# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: ctxvar_deep_callee_suspend ===
# Golden fixture (#1237): a ContextVar bound in a coroutine is visible to a DEEP
# callee that reads it AFTER the coroutine parked and resumed (a channel receive
# forces the suspend). The deep callee never receives the value as a parameter —
# it reads the implicit coroutine-local context, which must survive park/resume.
ContextVar[int64] CUR = ContextVar[int64]("cur", default=-1)

def deep() -> int64:
    # Two frames below the `set`, no parameter threads the value here.
    return CUR.get()

def worker(channel[int64] gate, channel[int64] out):
    auto tok = CUR.set(42)
    auto g0 = <-gate  # park here until main releases us (suspend)
    out <- deep()  # read the binding after the resume
    CUR.reset(tok)

def c0_main():
    auto gate = channel[int64](1)
    auto out = channel[int64](1)
    scope:
        spawn worker(gate, out)
        gate <- 0  # release the worker
        print(<-out)

# === case: ctxvar_default_and_lookup_error ===
# Golden fixture (#1237): `get()` returns the construction default when the
# variable is unbound in this coroutine; a variable with NO default raises a
# catchable LookupError — proving the raising runtime call is lowered as an
# `invoke` so `try/except` catches it (not a process abort).
ContextVar[int64] WITH_DEFAULT = ContextVar[int64]("wd", default=5)
ContextVar[int64] NO_DEFAULT = ContextVar[int64]("nd")

def c1_main() -> int64:
    print(WITH_DEFAULT.get())  # 5 — default, never set
    try:
        auto x = NO_DEFAULT.get()
        print(x)  # unreached
    except Exception as e:
        print("caught")
    return 0

# === case: ctxvar_nested_reset_unwind ===
# Golden fixture (#1237): a nested binding is restored to the previous value on
# BOTH a normal return and an exception unwinding — the restore runs from a
# `finally`, which Zap executes on either exit path.
ContextVar[int64] X = ContextVar[int64]("x", default=0)

def nested(bool boom):
    auto tok = X.set(2)  # shadow the outer binding
    try:
        if boom:
            raise "boom"
    finally:
        X.reset(tok)  # restore on normal AND exceptional exit

def c2_main() -> int64:
    auto t0 = X.set(1)
    print(X.get())  # 1
    nested(False)  # sets 2, restores in finally (normal exit)
    print(X.get())  # 1 — restored
    try:
        nested(True)  # sets 2, raises; finally restores during unwind
    except Exception as e:
        print("caught")
    print(X.get())  # 1 — restored on unwind
    X.reset(t0)
    return 0

# === case: ctxvar_typed_values ===
# Golden fixture (#1237): a ContextVar carries values of a scalar (int64), a
# reference struct, and a GC-heap str — exercising that a reference value stored
# in the coroutine context is correctly ROOTED (traced + kept alive) while a
# scalar word is stored without being mis-scanned as a pointer. A GC is forced
# between the `set` and the `get` to prove the stored references survive.
# (Nested-generic value types like list[int64] are a documented follow-up —
# the shared `chan_elem_from_expr` path resolves only simple/named element
# types today, as AtomicArray[T] and channel[T] do.)
struct Span:
    int64 id

ContextVar[int64] A = ContextVar[int64]("a", default=0)
ContextVar[Span] B = ContextVar[Span]("b")
ContextVar[str] C = ContextVar[str]("c", default="none")

def churn():
    # Allocate garbage to encourage a collection while the context holds live
    # references (Span, str) — they must not be reclaimed.
    int64 i = 0
    while i < 10000:
        list[int64] tmp = [i, i + 1, i + 2]
        i = i + 1

def c3_main():
    auto ta = A.set(7)
    auto tb = B.set(Span(id=99))
    auto tc = C.set("hello")
    churn()
    print(A.get())  # 7
    print(B.get().id)  # 99
    print(C.get())  # hello
    A.reset(ta)
    B.reset(tb)
    C.reset(tc)

def main():
    print("== case: ctxvar_deep_callee_suspend ==")
    c0_main()
    print("== case: ctxvar_default_and_lookup_error ==")
    c1_main()
    print("== case: ctxvar_nested_reset_unwind ==")
    c2_main()
    print("== case: ctxvar_typed_values ==")
    c3_main()
