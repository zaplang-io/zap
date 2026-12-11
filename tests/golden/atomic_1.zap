# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 2 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: atomic_cas ===
# Golden: a compare-and-swap retry loop (I#176) — the lock-free idiom. Each of
# four coroutines increments a shared `Atomic[int64]` `iters` times, but instead
# of `add` it spins `load` / `compare_and_swap(cur, cur + 1)` until its CAS wins,
# re-reading on a lost race. A correct CAS (indivisible, and reporting success
# truthfully) makes every increment land exactly once, so the total is
# `n * iters`; a CAS that lied about success or was not atomic would lose
# updates. Joined by a WaitGroup; deterministic under both collectors.
def worker(Atomic[int64] a, sync.WaitGroup wg, int64 iters):
    for i in range(0, iters):
        auto swapped = False
        while not swapped:
            auto cur = a.load()
            swapped = a.compare_and_swap(cur, cur + 1)
    sync.done(wg)

def c0_main():
    Atomic[int64] a = Atomic(0)
    auto wg = sync.waitgroup()
    auto n = 4
    auto iters = 20000
    for k in range(0, n):
        sync.add(wg, 1)
        spawn worker(a, wg, iters)
    sync.wait(wg)
    print(a.load())

# === case: atomic_field_default ===
# Golden (#1152): a struct field whose default is a generic constructor is
# evaluated during construction, both when the caller omits the field and when
# it supplies one explicitly. Before #1152 the field-default initializer was
# left un-monomorphized, so the generic `Atomic(...)` constructor reached
# codegen as a bare "call to unknown function 'Atomic'".
#
# Covers: omitted vs explicit initializers; independent per-instance atomic
# state across two instances (the point for memcached's per-client socket
# state, zaplang-io/memcached#2); multiple Atomic fields; two Atomic widths
# (int64 and bool); Atomic fields alongside non-atomic defaulted fields; a
# non-zero `Atomic(N)` default; and a user generic-struct default (`Box(5)`) —
# the fix routes *every* generic constructor in a field default through the
# same monomorphization as a `let` initializer, not just `Atomic`.


def b2i(bool x) -> int64:
    if x:
        return 1
    return 0


struct Box[T]:
    T value


struct Client:
    Atomic[int64] state = Atomic(0)
    Atomic[int64] generation = Atomic(7)
    Atomic[bool] closed = Atomic(False)
    int64 id = 42
    str name = "client"
    Box[int64] boxed = Box(5)


def c1_main():
    # Fully omitted: every field comes from its default initializer.
    auto a = Client()
    print(a.state.load())  # 0
    print(a.generation.load())  # 7
    print(b2i(a.closed.load()))  # 0
    print(a.id)  # 42
    print(a.name)  # client
    print(a.boxed.value)  # 5

    # Independence: mutate a's atomic state, then build a second instance. The
    # second instance must see pristine defaults — the defaults are evaluated
    # fresh per construction, so the two clients share nothing.
    a.state.store(99)
    print(a.generation.add(3))  # 10 (returns the new value)
    a.closed.store(True)
    auto b = Client()
    print(a.state.load())  # 99
    print(a.generation.load())  # 10
    print(b2i(a.closed.load()))  # 1
    print(b.state.load())  # 0  — independent of a
    print(b.generation.load())  # 7
    print(b2i(b.closed.load()))  # 0

    # Explicit initializer: supplying the field at construction behaves exactly
    # like the omitted/defaulted form.
    auto c = Client(state=Atomic(0), generation=Atomic(7))
    print(c.state.load())  # 0
    print(c.generation.load())  # 7
    print(c.boxed.value)  # 5  — the omitted field still defaults

def main():
    print("== case: atomic_cas ==")
    c0_main()
    print("== case: atomic_field_default ==")
    c1_main()
