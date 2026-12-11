# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 18 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: arch_crc32c ===
# Golden fixture: the curated arch intrinsics module (I#139 Tier 2, #962, D-0199)
# — hardware CRC32C (Castagnoli), end to end.
#
# `when target.arch` keeps exactly the one arch module that matches the build
# (x86_64 or aarch64 on CI); both lower `crc32c_u8` to that arch's hardware CRC32C
# instruction (x86 SSE4.2 `crc32`, aarch64 CRC32C ext). Folding the hardware step
# over the bytes with the standard CRC32C init (0xFFFFFFFF) / final XOR
# (0xFFFFFFFF) must (a) equal the portable `hash.crc32c` wrapper and (b) equal the
# well-known CRC32C check value of "123456789", 0xE3069283 = 3808858755. Because
# the result is value-identical on every arch and CPU, this golden's output is the
# same on every CI box. CRC32C is Castagnoli, NOT the ISO/zlib CRC32.
#
# The fold is carried in int64 (the crc32c intrinsic takes/returns at the uint
# boundary) and the result is masked to its low 32 bits (`& 0xFFFFFFFF`) before
# comparison, since the 32-bit CRC lives in the low word of the int64.
when target.arch == .x86_64:
    import arch.x86_64 as a
elif target.arch == .aarch64:
    import arch.aarch64 as a

def fold_crc32c(bytes data) -> int64:
    int64 crc = 4294967295
    for i in range(0, len(data)):
        crc = int64(a.crc32c_u8(crc, data[i]))
    return (crc ^ 4294967295) & 4294967295

def c0_main():
    auto data = b"123456789"
    auto raw = fold_crc32c(data)
    auto lib = int64(hash.crc32c(data)) & 4294967295
    # The friendly wrapper is identical to the raw hardware intrinsic folded.
    print(raw == lib)
    # ...and both equal the canonical CRC32C/iSCSI check value (0xE3069283).
    print(raw == 3808858755)

# === case: arch_popcount_prefetch ===
# Golden fixture: arch intrinsics `popcount_*` and `prefetch` (I#139 Tier 2,
# #962, D-0199). popcount lowers to the hardware population count (x86 `POPCNT` /
# aarch64 `CNT`) and is architecture-universal; its result is exact and the same
# everywhere. prefetch lowers to a locality hint (`PREFETCHh` / `PRFM`) that never
# faults and may be dropped — the program is correct whether or not it is honoured,
# which is exactly what this fixture asserts (it prefetches a buffer at every
# locality then uses it normally).
when target.arch == .x86_64:
    import arch.x86_64 as a
elif target.arch == .aarch64:
    import arch.aarch64 as a

def c1_main():
    print(int64(a.popcount_u64(255)))  # 8 bits set
    print(int64(a.popcount_u32(4294967295)))  # 32 bits set
    print(int64(a.popcount_u64(0)))  # 0 bits set
    auto buf = b"abcdefgh"
    a.prefetch(buf)  # default locality (T0)
    a.prefetch(buf, 0)  # NTA (non-temporal)
    a.prefetch(buf, 3)  # T0 (all cache levels)
    print(len(buf))  # 8 — the hint changed nothing observable

# === case: atomicarray_basic ===
# Surface coverage for the built-in AtomicArray[T] (#844): fixed-capacity array
# of seq_cst CAS-able slots. Covers len(), zero-initialised load, store, and
# compare_and_swap (success, then a stale failure that leaves the slot intact),
# for both a word element (int64) and a reference element (str). CAS is
# POINTER-IDENTITY (like every concurrent.* structure, D-0078), so the reference
# case reuses the same `str` object for the expected value. Deterministic;
# identical under both collectors; no heap-byte assertions.

def b2i(bool x) -> int64:
    if x:
        return 1
    return 0

def c2_main():
    # Word slots (int64).
    AtomicArray[int64] a = AtomicArray[int64](4)
    print(a.len())  # 4
    print(a.load(0))  # 0  (zero-initialised)
    a.store(2, 42)
    print(a.load(2))  # 42
    print(b2i(a.compare_and_swap(2, 42, 99)))  # 1  (matches -> swapped)
    print(a.load(2))  # 99
    print(b2i(a.compare_and_swap(2, 42, 7)))  # 0  (stale expected -> no swap)
    print(a.load(2))  # 99 (unchanged)

    # Reference slots (str): CAS compares object identity, so reuse `a0`.
    auto a0 = "alpha"
    auto b0 = "beta"
    AtomicArray[str] s = AtomicArray[str](2)
    s.store(0, a0)
    print(s.load(0))  # alpha
    print(b2i(s.compare_and_swap(0, a0, b0)))  # 1  (identity match -> swapped)
    print(s.load(0))  # beta
    print(b2i(s.compare_and_swap(0, a0, a0)))  # 0  (slot now b0 -> no swap)
    print(s.load(0))  # beta

# === case: cache_distinct_args ===
# @cache keys on the WHOLE typed argument tuple (#666): distinct argument
# tuples get distinct cache entries, and the key is order-sensitive, so
# `combine(1, 2)` and `combine(2, 1)` are different entries each computed once,
# while a repeated `combine(1, 2)` is a hit. Deterministic observable-effect
# golden (the `compute` lines), single coroutine.
@cache
def combine(int64 a, int64 b) -> int64:
    print("compute", a, b)
    return a * 10 + b

def c3_main():
    print(combine(1, 2))
    print(combine(1, 2))
    print(combine(2, 1))
    print(combine(1, 2))

# === case: cache_memoize_once ===
# @cache memoization (#666, D-0115, epic #661). A side effect in the body — the
# `computing` print — runs exactly ONCE across repeated identical calls: the
# generated module-level dict (real Zap, visible via `zap expand`) memoizes by
# the argument tuple. The assertion is the observable effect count (how many
# `computing` lines appear), which is deterministic on the single `main`
# coroutine and depends on neither timing nor heap bytes. A second distinct
# argument gets its own entry and so is computed once more.
@cache
def square(int64 n) -> int64:
    print("computing", n)
    return n * n

def c4_main():
    print(square(3))
    print(square(3))
    print(square(3))
    print(square(4))
    print(square(4))

# === case: cache_stacking ===
# @cache stacks with another decorator bottom-up (#666). Written `@traced` over
# `@cache`, this is Python's `traced(cache(work))`: `@cache` (nearest the def)
# wraps the body, and `@traced` wraps the cache, so the trace fires on EVERY
# call — including a cache hit — while the body's `work` print fires only on a
# miss. Deterministic observable-effect golden.
decorator traced:
    def before(ctx):
        print("call", ctx.name)

@traced
@cache
def work(int64 n) -> int64:
    print("work", n)
    return n + 1

def c5_main():
    print(work(5))
    print(work(5))

# === case: coroutine_park_migrate_exit ===
# Golden fixture: a coroutine that PARKS, is resumed on a different worker
# thread, and then RETURNS from its entry function (I#869).
#
# The M:N scheduler resumes a parked coroutine on whichever worker M picks it up,
# so a coroutine can start on one OS thread and finish on another. The runtime's
# coroutine bootstrap (`g_bootstrap`, zaprt.c) must, once the coroutine's body
# returns, swap back into the scheduler context of the M that is running it NOW —
# not the M it started on. `cur_m` is a `__thread` variable, and at `-O2` on
# aarch64 the compiler keeps the thread-local's *address* in a callee-saved
# register across the whole body (a context switch restores it unchanged), so a
# naive "re-read cur_m" after the body read the OLD thread's M and swapped into a
# scheduler stack another thread was still running on: SIGSEGV /
# "stack smashing detected", ~every run. It passed at `-O0` and on x86_64 only
# because of how those targets address TLS.
#
# Every worker below parks at least once (a blocking channel receive) before it
# returns; many rounds of many coroutines on a multi-worker scheduler make
# cross-thread resumption certain. The totals are order-independent, so the
# output is deterministic however the scheduler interleaves them.

def worker(channel[int64] ch, channel[int64] done):
    int64 v = <-ch
    done <- v

# Parks TWICE (two blocking receives), so it can migrate more than once before it
# finishes.
def relay(channel[int64] a, channel[int64] b, channel[int64] done):
    int64 x = <-a
    int64 y = <-b
    done <- x + y

def c6_main():
    # Phase 1: many single-park coroutines per round, many rounds.
    int64 total = 0
    for round in range(20):
        auto ch = channel[int64]()
        auto done = channel[int64](64)
        scope:
            for i in range(64):
                spawn worker(ch, done)
            for i in range(64):
                ch <- i
        for i in range(64):
            total = total + <-done
    print("single-park total", total)

    # Phase 2: double-park coroutines.
    int64 total2 = 0
    for round in range(10):
        auto a = channel[int64]()
        auto b = channel[int64]()
        auto done2 = channel[int64](32)
        scope:
            for i in range(32):
                spawn relay(a, b, done2)
            for i in range(32):
                a <- i
            for i in range(32):
                b <- 100 + i
        for i in range(32):
            total2 = total2 + <-done2
    print("double-park total", total2)

# === case: cpu_introspect ===
# Golden fixture: sys CPU-feature introspection (#943, ISA-acceleration epic
# #139). Env- and arch-independent: it asserts SHAPES, never a specific feature,
# so the output is identical on x86-64 and aarch64 CI boxes.
#   - every supported arch has its mandatory baseline (SSE2 on x86, NEON on arm),
#     so `cpu_has("sse2") or cpu_has("neon")` is always true;
#   - an unknown / arch-foreign name is false, never an error;
#   - cpu_source() is a non-empty detection-path label;
#   - cpu_sve_vl() is a non-negative byte count (0 when there is no SVE).
def c7_main():
    if sys.cpu_has("sse2") or sys.cpu_has("neon"):
        print("has_baseline")
    if not sys.cpu_has("totally-made-up-feature"):
        print("unknown_is_false")
    if len(sys.cpu_source()) > 0:
        print("has_source")
    if sys.cpu_sve_vl() >= 0:
        print("sve_vl_nonneg")

# === case: depends_cache ===
# Golden fixture: per-request caching — a shared dependency resolves once
# (I#466, D-0092).
#
# Two handler parameters both `Depends(get_db)`. The adapter body is the
# per-request scope, so the provider is resolved into ONE local and reused:
#
#     def handler$adapter(Request req) -> Response:
#         DB get_db$dep = get_db()          # runs once
#         return handler(req, get_db$dep, get_db$dep)
#
# `get_db` prints "build db" each time it actually runs. If caching holds it
# prints exactly once per request; both parameters see the same DB, so
# `a.conn + b.conn == 2`. (FastAPI's default `use_cache=True`.)

struct Request:
    str path

struct Response:
    int64 status

struct DB:
    int64 conn

def get_db() -> DB:
    print("build db")
    return DB(1)

struct App:
    def get(self, str path, fn(Request) -> Response h):
        Request req = Request(path)
        fn(Request) -> Response f = h
        Response r = f(req)
        print(path + " -> " + str(r.status))

@app.get("/x")
def handler(Request req, DB a = Depends(get_db), DB b = Depends(get_db)) -> Response:
    return Response(a.conn + b.conn)

def c8_main():
    auto app = App()
    print("ready")

# === case: fnvalue_from_list_1348 ===
# Calling a first-class function value read back from a typed collection (#1348).
#
# A `fn(..) -> R` value stored in a `list`/`dict` (or a collection-typed struct
# field) and read back by iteration or indexing used to lose its function type
# (the element kind collapsed to a bare pointer), so the call site fell back to
# a top-level name lookup and failed with ZAP6001. A dedicated `Elem::Func`
# element kind now preserves the signature, so the call lowers to an indirect
# closure call and actually runs. This fixture proves every read form executes:
# a local list (iterated and indexed), a struct-field list, an `auto` binding,
# a callable with parameters, a non-scalar (`list`) result, a dict value, and
# the otel #3 observable-gauge shape (a list of callbacks each returning a list).


def sample() -> int64:
    return 42


def dbl(int64 x) -> int64:
    return x * 2


def observe() -> list[int64]:
    return [1, 2, 3]


struct Meter:
    list[fn() -> list[int64]] gauges


def c9_main():
    # Local list, iterated.
    list[fn() -> int64] callbacks = [sample]
    for callback in callbacks:
        print(callback())
    # Indexed directly.
    print(callbacks[0]())
    # Indexed into an unannotated `auto` binding, then called.
    auto first = callbacks[0]
    print(first())
    # A callable with a parameter, iterated and indexed.
    list[fn(int64) -> int64] fns = [dbl]
    for f in fns:
        print(f(21))
    print(fns[0](21))
    # A dict value that is a function value.
    dict[str, fn() -> int64] handlers = {"a": sample}
    print(handlers["a"]())
    # The otel #3 shape: a struct-field list of callbacks each returning a list.
    Meter m = Meter([observe])
    for g in m.gauges:
        print(g())
    print(m.gauges[0]())

# === case: lock_os_thread ===
# Golden: LockOSThread — pin a coroutine to its own dedicated OS thread, run it
# (including across a channel park), then unlock and rejoin (ticket #172).
#
# The `pinned` coroutine calls `runtime.lock_os_thread()`, which migrates it onto
# a private dedicated M (OS thread) that runs only this coroutine. It then PARKS
# on an unbuffered channel receive — proving a pinned coroutine that blocks is
# re-scheduled back onto its OWN dedicated thread (not the shared pool) — and on
# wake computes a result, calls `runtime.unlock_os_thread()` (which returns it to
# the shared pool and tears the dedicated thread down), stores the result, and
# finishes. `main` joins it via a WaitGroup. The deterministic output (42) only
# appears if the pin/park/resume/unpin/rejoin cycle is correct; green under both
# collectors (the dedicated M participates in GC like any worker).

def pinned(channel[int64] ch, Atomic[int64] out, sync.WaitGroup wg):
    runtime.lock_os_thread()
    auto v = <-ch  # park while pinned; resume on the dedicated M
    auto s = v * 2
    runtime.unlock_os_thread()
    out.store(s)
    sync.done(wg)

def c10_main():
    auto ch = channel[int64]()
    Atomic[int64] out = Atomic(0)
    auto wg = sync.waitgroup()
    sync.add(wg, 1)
    spawn pinned(ch, out, wg)
    ch <- 21  # rendezvous with the pinned receiver
    sync.wait(wg)
    print(out.load())

# === case: memory_error_raise ===
# Golden (#882): user-raised `MemoryError` is catchable by name and as its
# parent `Exception`; and the types are distinct in the other direction too — an
# `except MemoryError` does NOT catch a `RuntimeError`, which propagates to the
# enclosing `except RuntimeError`.
def c11_main():
    try:
        raise MemoryError("boom")
    except MemoryError as e:
        print(e)

    try:
        raise MemoryError("boom-as-exception")
    except Exception as e:
        print(e)

    try:
        try:
            raise RuntimeError("runtime-not-memory")
        except MemoryError:
            print("WRONG-memoryerror-caught-runtimeerror")
    except RuntimeError as e:
        print(e)

# === case: multiversion_basic ===
# Golden fixture: @multiversion function dispatch (#944, ISA-acceleration epic
# #139). A kernel is compiled into one clone per CPU-feature tier + a runtime
# resolver/dispatcher reading cpu_features (#943). Whichever clone the host
# actually selects, the RESULT must be identical — that correctness invariant is
# what makes multiversioning safe, and it is arch- and CPU-independent, so this
# golden's output is the same on every CI box. (The companion
# `multiversion_generic` fixture forces the baseline `default` clone via
# ZAP_CPU=generic and must print the same numbers — proving the fallback path and
# that a feature-absent host never hits a SIGILL.)
@multiversion("avx2", "sse4.2", "default")
def sum_sq(int64 n) -> int64:
    int64 acc = 0
    for i in range(0, n):
        acc = acc + i * i
    return acc

def c12_main():
    print(sum_sq(0))
    print(sum_sq(1))
    print(sum_sq(5))
    print(sum_sq(10))
    print(sum_sq(100))

# === case: netpoller ===
# Golden fixture: netpoller — non-blocking I/O readiness for the M:N scheduler
# (ticket #80, D-0008, design/0005-concurrency.md "Blocking syscalls").
#
# The netpoller has no language-level I/O surface yet (sockets are #79, signals
# #77), so the end-to-end exercise lives in the runtime behind the internal
# `__netpoll_selftest()` hook, which this golden invokes. The self-test runs the
# scheduler with a SINGLE worker M, then:
#
#   1. spawns a reader coroutine that blocks on a not-yet-ready pipe fd — it must
#      PARK its G and free the one M, or the writer coroutine (which wakes it)
#      could never be scheduled and the program would deadlock — and a writer
#      coroutine that makes the fd ready; the reader wakes on readiness and reads
#      the byte. This proves a blocked G parks and its M is freed to run others.
#   2. parks on a second fd that never becomes ready and confirms the wait
#      returns when its deadline expires.
#
# It returns the number of sub-checks that passed (2 on full success), so the
# output is deterministic no matter how the scheduler interleaves. The self-test
# runs identically under both collectors (Boehm default + precise Immix).

def c13_main():
    print(__netpoll_selftest())

# === case: signal_notify ===
# Golden fixture: signals — `signal.notify` delivery (ticket #77, D-0058).
#
# `signal.notify(Signal.SIGUSR1)` takes over SIGUSR1's disposition and returns a
# cap-1 coalescing channel[Signal]. The internal `__raise_signal(10)` test hook
# sends SIGUSR1 to the process; the dedicated signal thread's handler writes the
# self-pipe (registered with the netpoller, I#80), the signal thread dispatches,
# and the value is delivered to the channel. The receive blocks until delivery,
# so the output is deterministic. `int64(sig)` is the signal number (10 = USR1).
#
# Coalescing (a second edge dropped on a full cap-1 channel) is covered by
# `signal_selftest.zap`; this exercises the end-to-end language surface.

def c14_main() -> int64:
    auto ch = signal.notify(Signal.SIGUSR1)
    __raise_signal(10)
    auto sig = <-ch
    print(int64(sig))
    return 0

# === case: signal_selftest ===
# Golden fixture: signals — self-pipe + netpoller + dispatch + coalescing
# (ticket #77, D-0058, design/0005-concurrency.md "Signals").
#
# The full `signal.notify` / `@on_signal` / `scope(cancel_on=..)` surface is
# exercised by other goldens; this one drives the low-level runtime mechanism
# end-to-end behind the internal `__signal_selftest()` hook (mirroring the
# netpoller's `__netpoll_selftest()`). The self-test:
#
#   1. subscribes to SIGUSR2 via the same path `signal.notify` uses — a cap-1
#      coalescing channel wired to the dedicated signal thread, whose handler
#      writes a self-pipe registered with the netpoller (I#80); the signal
#      thread parks on the netpoller and dispatches on readiness;
#   2. raises SIGUSR2 twice: the first is delivered to the cap-1 channel, the
#      second COALESCES (the buffer is full), proving "signals are edges, not a
#      queue" (D-0058);
#   3. receives exactly one delivery of the right value and confirms the channel
#      is then empty (the second edge was dropped).
#
# Returns the number of sub-checks that passed (2 on full success), so the output
# is deterministic. Runs identically under both collectors (Boehm + Immix).

def c15_main():
    print(__signal_selftest())

# === case: sync_basics ===
# Golden fixture: sync primitives, single-threaded fast paths (ticket #103,
# D-0032). Exercises Mutex lock/unlock/trylock, Once begin/end, and a WaitGroup
# whose counter is driven to zero before the wait — all on the main thread, so
# every path is deterministic without relying on scheduler interleaving.
#
# `trylock`/`once_begin` return bool; following the set-membership golden
# convention, booleans are printed via an `if` that emits 1/0 (so the output
# does not depend on how a bare bool renders).
def c16_main():
    auto mu = sync.mutex()
    sync.lock(mu)
    # trylock on a held mutex fails.
    if sync.trylock(mu):
        print(1)
    else:
        print(0)
    sync.unlock(mu)
    # trylock on a free mutex succeeds; release it again.
    if sync.trylock(mu):
        print(1)
    else:
        print(0)
    sync.unlock(mu)

    auto o = sync.once()
    # First caller wins; a second call after once_end is a no-op (returns false).
    if sync.once_begin(o):
        print(1)
        sync.once_end(o)
    else:
        print(0)
    if sync.once_begin(o):
        print(1)
        sync.once_end(o)
    else:
        print(0)

    # A WaitGroup already at zero returns from wait() immediately.
    auto wg = sync.waitgroup()
    sync.add(wg, 2)
    sync.done(wg)
    sync.done(wg)
    sync.wait(wg)
    print(99)

# === case: target_feature_dispatch ===
# Golden fixture: a user `@target_feature` function called through the safe
# idiom (I#139, #963, D-0200). `@target_feature("avx2")` (x86) / "neon" (aarch64)
# compiles the kernel with that feature enabled; it is unsafe to call directly,
# so the call sits inside an `unsafe:` block guarded by `arch.cpu_has(...)` — the
# programmer's assertion that the feature is present. The kernel is called only
# when the guard holds; when it does not, the portable `else` computes the same
# value. Either way the result is identical (49), so the output is the same on
# every CI box whether or not the host actually has the feature (no SIGILL). This
# exercises the @target_feature LLVM feature-stamp surviving the -O2/LTO pipeline.
when target.arch == .x86_64:
    @target_feature("avx2")
    def kernel(int64 n) -> int64:
        return n * n
elif target.arch == .aarch64:
    @target_feature("neon")
    def kernel(int64 n) -> int64:
        return n * n

def feat() -> str:
    when target.arch == .x86_64:
        return "avx2"
    elif target.arch == .aarch64:
        return "neon"
    else:
        return "default"

def c17_main():
    if arch.cpu_has(feat()):
        unsafe:
            print(kernel(7))
    else:
        print(49)

def main():
    print("== case: arch_crc32c ==")
    c0_main()
    print("== case: arch_popcount_prefetch ==")
    c1_main()
    print("== case: atomicarray_basic ==")
    c2_main()
    print("== case: cache_distinct_args ==")
    c3_main()
    print("== case: cache_memoize_once ==")
    c4_main()
    print("== case: cache_stacking ==")
    c5_main()
    print("== case: coroutine_park_migrate_exit ==")
    c6_main()
    print("== case: cpu_introspect ==")
    c7_main()
    print("== case: depends_cache ==")
    c8_main()
    print("== case: fnvalue_from_list_1348 ==")
    c9_main()
    print("== case: lock_os_thread ==")
    c10_main()
    print("== case: memory_error_raise ==")
    c11_main()
    print("== case: multiversion_basic ==")
    c12_main()
    print("== case: netpoller ==")
    c13_main()
    print("== case: signal_notify ==")
    c14_main()
    print("== case: signal_selftest ==")
    c15_main()
    print("== case: sync_basics ==")
    c16_main()
    print("== case: target_feature_dispatch ==")
    c17_main()
