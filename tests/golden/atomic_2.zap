# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 2 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: atomic_counter ===
# Golden: concurrent atomic increments converge to the EXACT total — no lost
# updates (I#176). Four real coroutines each do `iters` atomic `add(1)` on one
# shared `Atomic[int64]`, joined by a WaitGroup. `atomicrmw add` is indivisible,
# so the final value is `n * iters` regardless of interleaving: a non-atomic
# `load`/`+1`/`store` would race and drop updates, changing the count. The shared
# cell is passed by reference (it is a heap box), so all four workers hit the same
# word. Deterministic under both collectors.
def worker(Atomic[int64] a, sync.WaitGroup wg, int64 iters):
    for i in range(0, iters):
        a.add(1)
    sync.done(wg)

def c0_main():
    Atomic[int64] a = Atomic(0)
    auto wg = sync.waitgroup()
    auto n = 4
    auto iters = 50000
    for k in range(0, n):
        sync.add(wg, 1)
        spawn worker(a, wg, iters)
    sync.wait(wg)
    print(a.load())

# === case: atomic_pointer ===
# Golden: the POINTER variant of Atomic[T] is GC-correct (I#176). `Atomic[Node]`
# is a one-field box whose cell is a reference, so monomorphization gives it a
# normal precise per-struct descriptor marking that word as a pointer — the
# atomic slot is a GC root scanned like any other, with no special collector code
# (reusing the existing ZapTypeDesc machinery, per the issue). After an atomic
# `swap`, we churn a lot of garbage and force a collection: the value reachable
# ONLY through the atomic cell must survive (a mis-scanned slot would free it, and
# the read-back would crash or print garbage). A pointer `compare_and_swap` then
# swings the cell by identity. Deterministic under both collectors.
struct Node:
    int64 v

def b2i(bool x) -> int64:
    if x:
        return 1
    return 0

def churn(int64 n):
    for i in range(0, n):
        auto g = Node(v=i)

def c1_main():
    Atomic[Node] slot = Atomic(Node(v=1))
    Node n2 = Node(v=2)
    auto old = slot.swap(n2)
    churn(200000)
    gc.collect()
    auto cur = slot.load()
    print(old.v)
    print(cur.v)
    Node n3 = Node(v=3)
    print(b2i(slot.compare_and_swap(n2, n3)))
    churn(200000)
    gc.collect()
    print(slot.load().v)

def main():
    print("== case: atomic_counter ==")
    c0_main()
    print("== case: atomic_pointer ==")
    c1_main()
