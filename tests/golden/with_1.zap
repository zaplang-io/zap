# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 3 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: with_early_return ===
# Golden (I#185): an early `return` inside a `with` must still run `__exit__`
# (the motivating lock-release case). `f` returns from inside `with Guard():`;
# the cleanup stack walked by `return` runs `__exit__` (prints "exit") before the
# function returns 42. Proves structured early-exit cleanup for `with`.
struct Guard:
    int64 id
    def __enter__(self) -> Guard:
        print("enter")
        return self
    def __exit__(self):
        print("exit")

def f() -> int64:
    with Guard(1):
        print("in with")
        return 42
    return 0

def c0_main() -> int64:
    print(f())
    return 0

# === case: with_expect_raises ===
def boom():
    raise ValueError("kaboom")

def c1_main():
    with expect_raises(ValueError):
        boom()
    print("raise was caught")

# === case: with_lock ===
# Golden (I#185): `with lock:` is the idiomatic mutex guard. N OS threads each
# increment ONE shared non-atomic cell guarded by `with lk:` (the context-manager
# form of threading.Lock, lowered via __enter__/__exit__). The exact total
# (8 * 5000) proves the guard acquires on entry AND releases on normal loop-body
# exit every iteration — a dropped release would deadlock (harness timeout) and a
# missing acquire would lose updates. Mirrors threading_lock.zap but through the
# `with` protocol instead of explicit acquire()/release(). No heap-byte asserts.
def worker(list[int64] cell, Lock lk, int64 iters):
    for i in range(0, iters):
        list[int64] junk = [i, i, i]
        with lk:
            cell[0] = cell[0] + 1

def c2_main() -> int64:
    list[int64] cell = [0]
    auto lk = threading.Lock()
    auto iters = 5000
    list[Thread] ts = []
    for k in range(0, 8):
        ts.append(threading.Thread(target=lambda: worker(cell, lk, iters)))
    for t in ts:
        t.start()
    for t in ts:
        t.join()
    print(cell[0])
    return 0

def main():
    print("== case: with_early_return ==")
    c0_main()
    print("== case: with_expect_raises ==")
    c1_main()
    print("== case: with_lock ==")
    c2_main()
