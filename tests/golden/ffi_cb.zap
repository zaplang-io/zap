# Golden fixture: FFI-6 callbacks C->Zap (#546, epic #539; docs/design/c-ffi.md §6).
#
# A merged positive fixture (#2206): one program, one compile/link/run, each case
# prints a `== case: <stem> ==` banner (stems sorted). Every case is deterministic
# under BOTH collectors (gc-immix + gc-boehm) and ASan-clean, so the output is
# identical whichever the CI matrix builds.
#
# A bare top-level `def` passed to a `cfn[(int64) -> int64]` parameter is coerced
# to a bare C-ABI code address — a synthesized `<f>$cfn` reverse-boundary
# trampoline (crates/ir/src/lower/fnvalues.rs) — NOT a closure record. The C test
# shims (zaprt.c) invoke it like a real C library would.
#
# FFI-6a (#2259) extends this to a CAPTURING closure (a `lambda` / local fn value):
# the closure is rooted at the coercion site (FFI-4 handle in a per-site int64 slot)
# and recovered inside a per-site thunk `__zap_cfn_site<K>` via `zap_ffi_deref`, so
# its captured environment crosses the boundary — and survives a forced collection,
# on the main thread and on a C-spawned one — intact. The `capture_*` cases below
# pin this under BOTH collectors + ASan (the GC-critical half the host tests cannot
# reach).
#
# - capture_gc    : a capturing closure invoked synchronously whose body forces a
#                   collection, then reads a CAPTURED heap object back intact.
# - capture_spawn : a capturing closure fired on a C-spawned thread that churns
#                   (collecting on the foreign thread) and reads a captured int.
# - capture_sync  : the simplest capturing closure — a free int across a sync call.
#
# - call_sync : a C shim calls a Zap callback on the CURRENT thread (an M that is
#               BLOCKED in the extern bracket). `zap_ffi_cb_enter` flips it back
#               ACTIVE, runs the callback, `zap_ffi_cb_leave` marks it GC-safe.
# - recover   : the userdata round-trip — a rooted Zap object is handed to C as its
#               int64 handle-id token and recovered inside the callback via
#               `ffi.from_handle` (generation-validated).
# - root_gc   : §14 boundary/GC crux — the callback ALLOCATES and churns, forcing a
#               collection (and, under immix, an evacuation) WHILE C holds only the
#               `ffi.root` handle id to a Zap object; the object is recovered via
#               `ffi.from_handle` AFTER that in-callback GC and read intact, proving
#               the FFI root table kept it alive + pinned across the callback's own
#               collection (no premature reclamation).
# - spawn     : THE reverse-boundary crux — the callback fires on a thread C spawned
#               itself (raw pthread_create, never GC_pthread_create). `cb_enter`
#               must register that never-seen thread as a GC mutator before it
#               touches the heap, and the thread-exit destructor must unregister it.
# - spawn_gc  : the C-spawned callback ALLOCATES and churns, forcing collections on
#               the foreign thread while it holds fresh roots — they survive
#               (correct result), proving the foreign thread's roots are scanned.
#               Afterwards main churns too: a collection here would hang on a
#               leaked dead-thread registration, so a clean finish proves the
#               thread-exit destructor unregistered it.
# - stale     : a released handle id is a safe, catchable error — never a
#               type-confused read of the slot's new occupant (the generation tag).

extern "c":
    def zap_cbtest_call1(cfn[(int64) -> int64] cb, int64 x) -> int64
    def zap_cbtest_spawn_call1(cfn[(int64) -> int64] cb, int64 x) -> int64

struct Box:
    int64 v

# --- callbacks (all bare top-level, non-capturing defs) ---

def dbl(int64 n) -> int64:
    return n * 2

def inc(int64 n) -> int64:
    return n + 1

# Recover the rooted Box the token names, read its field.
def recover_box(int64 tok) -> int64:
    Box b = ffi.from_handle(tok)
    return b.v

# Allocate + churn so a collection (and, under immix, an evacuation) fires while
# this callback's fresh objects are live. The returned sum is deterministic
# regardless of how many GCs run.
def churn_cb(int64 n) -> int64:
    int64 acc = 0
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]
        acc = acc + g[0]
    return acc

# The §14 boundary/GC callback: C holds only the `ffi.root` handle id `tok` to a
# live Zap object. This callback first allocates and churns 50000 list objects to
# force a collection (an evacuation under immix) *inside the callback*, THEN
# recovers the rooted object via `ffi.from_handle`. A correct FFI root table marks
# the object in place in the pin pass, so it survives the in-callback GC and is
# read back intact. Returns the churn sum plus the recovered field so both the
# collection (sum) and the survival (field) are asserted deterministically.
def churn_then_recover(int64 tok) -> int64:
    int64 acc = 0
    for i in range(0, 50000):
        auto g = [i, i + 1, i + 2]
        acc = acc + g[0]
    Box b = ffi.from_handle(tok)
    return acc + b.v

def main():
    print("== case: call_sync ==")
    print(zap_cbtest_call1(dbl, 21))

    # FFI-6a (#2259): a CAPTURING closure (a `lambda` with a free variable) passed
    # to a `cfn` parameter. The closure is rooted at the coercion site and recovered
    # inside a per-site thunk; its captures ride the rooted record across the C
    # boundary — and across a forced collection — intact.

    # capture_gc: a capturing closure invoked synchronously whose body allocates and
    # churns 50000 lists (forcing a collection, an evacuation under immix) and then
    # reads a CAPTURED heap object (`data`). The captured list survives the callback's
    # own GC and its first element reads back intact. churn_cb(50000)=1249975000, so
    # the result is 1249975000 + data[0] = 1249975010.
    print("== case: capture_gc ==")
    auto data = [10, 20, 30]
    print(zap_cbtest_call1(lambda n: churn_cb(n) + data[0], 50000))

    # capture_spawn: THE reverse-boundary + capture crux — a capturing closure fires
    # on a thread C spawned with raw pthread_create (never seen by the collector). The
    # thunk's `zap_ffi_cb_enter` registers that thread; the closure's body churns
    # (forcing collections ON the foreign thread) and adds a captured int `offset`,
    # which survives. churn_cb(50000)=1249975000 + offset(500) = 1249975500.
    print("== case: capture_spawn ==")
    int64 offset = 500
    print(zap_cbtest_spawn_call1(lambda n: churn_cb(n) + offset, 50000))

    # capture_sync: the simplest capturing closure — a free int `base` carried across
    # a synchronous C callback. zap_cbtest_call1(cb, 42) -> cb(42) = 42 + 1000 = 1042.
    print("== case: capture_sync ==")
    int64 base = 1000
    print(zap_cbtest_call1(lambda n: n + base, 42))

    print("== case: recover ==")
    Box bx = Box(7)
    auto h = ffi.root(bx)
    print(zap_cbtest_call1(recover_box, h._id))
    h.release()

    print("== case: root_gc ==")
    # C holds only the root handle id across the callback; the object has no live
    # Zap reference inside churn_then_recover other than the FFI root table.
    Box rg = Box(7)
    auto hr = ffi.root(rg)
    print(zap_cbtest_call1(churn_then_recover, hr._id))
    hr.release()

    print("== case: spawn ==")
    print(zap_cbtest_spawn_call1(inc, 41))

    print("== case: spawn_gc ==")
    # churn_cb runs on a C-spawned thread; sum_{i=0}^{49999} i = 1249975000.
    print(zap_cbtest_spawn_call1(churn_cb, 50000))
    # Force a post-join collection on the main thread: it completes only if the
    # foreign thread's mutator registration was cleanly torn down at thread exit.
    int64 acc = 0
    for i in range(0, 50000):
        auto garbage = [i, i + 1]
        acc = acc + garbage[0]
    print("clean")

    print("== case: stale ==")
    Box a = Box(1)
    auto ha = ffi.root(a)
    int64 old = ha._id
    ha.release()
    # Re-root another object; it reuses the freed slot with a bumped generation.
    Box b2 = Box(2)
    auto hb = ffi.root(b2)
    try:
        Box bad = ffi.from_handle(old)
        print(bad.v)
    except ValueError:
        print("stale caught")
    hb.release()
