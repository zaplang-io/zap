# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 3 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: atomicarray_gc_survive ===
# AtomicArray[Node] reference slots are GC-correct under the moving collector
# (#844). Values reachable ONLY through the atomic-array slots must survive a
# collection — a mis-scanned or unforwarded slot would free/stale them and the
# read-back would crash or print garbage. One slot is left empty (null) to prove
# the trace skips null slots. After churning garbage and forcing a collection we
# read the survivors back; an identity compare_and_swap then swings a slot and a
# second collection confirms the new value survives too. Mirrors the Atomic[Node]
# pointer golden (atomic_pointer.zap). Deterministic under both collectors; no
# heap-byte assertions.
struct Node:
    int64 v

def b2i(bool x) -> int64:
    if x:
        return 1
    return 0

def churn(int64 n):
    for i in range(0, n):
        auto g = Node(v=i)

def c0_main():
    AtomicArray[Node] a = AtomicArray[Node](3)
    a.store(0, Node(v=10))
    a.store(2, Node(v=30))  # slot 1 stays empty (null) — must not be scanned as a ptr
    churn(200000)
    gc.collect()
    print(a.load(0).v)  # 10  (survived via the slot only)
    print(a.load(2).v)  # 30
    auto keep = a.load(0)
    Node n99 = Node(v=99)
    print(b2i(a.compare_and_swap(0, keep, n99)))  # 1   (identity match -> swapped)
    churn(200000)
    gc.collect()
    print(a.load(0).v)  # 99  (new value survived)
    print(a.load(2).v)  # 30  (untouched, survived twice)

# === case: depends_inject ===
# Golden fixture: reflection-driven handler adapter — `Depends(...)` injection
# (I#466, D-0092).
#
# The idiomatic FastAPI form: a handler declares a dependency as a parameter with
# a `Depends(provider)` default. Its type is `fn(Request, DB) -> Response`, which
# does NOT match the uniform `fn(Request) -> Response` seam. At the `@app.get`
# decoration site the compiler synthesizes a statically-typed adapter
#
#     def list_items$adapter(Request req) -> Response:
#         DB get_db$dep = get_db()
#         return list_items(req, get_db$dep)
#
# and registers THAT on the seam. `App.get` invokes the registered handler with a
# live Request to prove the dependency is resolved and flows through: `get_db()`
# returns DB(42), so the Response carries status 42 — produced by injection, not
# pulled off the request.

struct Request:
    str path

struct Response:
    int64 status

struct DB:
    int64 conn

def get_db() -> DB:
    return DB(42)

struct App:
    def get(self, str path, fn(Request) -> Response h):
        Request req = Request(path)
        fn(Request) -> Response f = h
        Response r = f(req)
        print(path + " -> " + str(r.status))

@app.get("/items")
def list_items(Request req, DB db = Depends(get_db)) -> Response:
    return Response(db.conn)

def c1_main():
    auto app = App()
    print("ready")

# === case: sync_mutex_waitgroup ===
# Golden fixture: a Mutex under real coroutine contention, joined by a
# WaitGroup (ticket #103, D-0032). Four workers each push `iters` elements onto
# one shared deque, serialized by a shared Mutex (deque ops are not internally
# synchronized, so the lock is what keeps the concurrent appends from racing).
# `main` registers the work on a WaitGroup, spawns the fire-and-forget workers,
# and `wait()`s for all four to call `done()` — the D-0032 join pattern. The
# final length is n*iters regardless of interleaving, so the output is
# deterministic while still proving the lock and the join both work (a dropped
# lock would corrupt the deque and change the count; a broken wait would print
# before the workers finished).
def worker(sync.Mutex mu, deque[int64] d, sync.WaitGroup wg, int64 iters):
    auto i = 0
    while i < iters:
        sync.lock(mu)
        d.append(1)
        sync.unlock(mu)
        i = i + 1
    sync.done(wg)

def c2_main():
    auto mu = sync.mutex()
    auto d = deque[int64]()
    auto wg = sync.waitgroup()
    auto n = 4
    auto iters = 1000
    auto k = 0
    while k < n:
        sync.add(wg, 1)
        spawn worker(mu, d, wg, iters)
        k = k + 1
    sync.wait(wg)
    print(len(d))

def main():
    print("== case: atomicarray_gc_survive ==")
    c0_main()
    print("== case: depends_inject ==")
    c1_main()
    print("== case: sync_mutex_waitgroup ==")
    c2_main()
