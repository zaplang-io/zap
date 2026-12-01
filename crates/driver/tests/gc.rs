//! Precise GC (ticket #48) behavioral tests that need the Immix collector and a
//! runtime knob, so they run only under the `gc-immix` build (and the `llvm`
//! toolchain). The behavior-identical golden programs (`gc_alloc_stress`,
//! `gc_large_live_set`, `gc_parked_coroutine`, and the pre-existing `gc_stress`)
//! run under both collectors via the ordinary golden harness; these assert the
//! precise collector additionally *reclaims* unreachable garbage.

#![cfg(all(feature = "codegen", feature = "gc-immix"))]

use std::process::Command;

/// Compile and run `src` with an Immix heap cap (`ZAP_GC_HEAP_LIMIT`, bytes) and
/// return (success, stdout, stderr).
fn run_capped(src: &str, limit: u64) -> (bool, String, String) {
    // Unique per call: the tests run in parallel in one process, so a shared
    // path would race.
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("zapgc-test-{}-{}", std::process::id(), seq));
    std::fs::create_dir_all(&dir).unwrap();
    // Unique stem: `zapc run` derives the compiled executable name from the
    // source stem (temp_dir/zap-<stem>), so two parallel runs need distinct
    // stems or they clobber each other's executable.
    let path = dir.join(format!("prog{}_{}.zap", std::process::id(), seq));
    std::fs::write(&path, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zapc"))
        .arg("run")
        .arg(&path)
        .env("ZAP_GC_HEAP_LIMIT", limit.to_string())
        .output()
        .expect("run zapc");
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Compile and run `src` with an Immix heap cap and return the full
/// `std::process::Output` (status included), so a test can inspect the exit
/// signal, not just success/stdout/stderr.
fn run_capped_output(src: &str, limit: u64) -> std::process::Output {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(2_000_000);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("zapgc-test-{}-{}", std::process::id(), seq));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("prog{}_{}.zap", std::process::id(), seq));
    std::fs::write(&path, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zapc"))
        .arg("run")
        .arg(&path)
        .env("ZAP_GC_HEAP_LIMIT", limit.to_string())
        .output()
        .expect("run zapc");
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// OOM policy (D-0118, #697): a program whose LIVE set grows past the heap cap
/// must abort with a clean `zap: out of memory` on stderr and a nonzero exit —
/// NOT a nil-deref SIGSEGV. Before the fix an exhausted allocator returned NULL
/// and generated code stored into it unchecked, faulting at address 0; the fix
/// routes every exhaustion path through `zap_oom`, which prints the message and
/// aborts. This is the deterministic Immix leg (the cap is Immix-only); the Boehm
/// leg — NULL from `GC_MALLOC` when bdwgc's default `GC_oom_fn` returns 0 — shares
/// the same `zap_oom` guard and is described in the PR (bdwgc exhaustion is not
/// deterministically reproducible in a unit test, unlike the explicit cap).
///
/// The list grows without bound, so once the retained elements plus their backing
/// buffer exceed the cap the next collection finds the live set over the limit and
/// `zap_oom` fires; the 100M loop bound is only a safety ceiling — the abort lands
/// after a few MiB of live data, long before it is reached.
#[test]
fn immix_oom_aborts_cleanly_not_segfault() {
    let src = "def main():\n    \
                   list[int64] xs = []\n    \
                   for i in range(0, 100000000):\n        \
                       xs.append(i)\n    \
                   print(len(xs))\n";
    // 8 MiB cap: an ever-growing live list cannot be reclaimed, so it crosses the
    // cap and aborts — deterministic regardless of timing or core count.
    let out = run_capped_output(src, 8 * 1024 * 1024);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "an unbounded live set under the cap must not complete; stdout={stdout:?} stderr={stderr:?}"
    );
    // The clean OOM message is the crux: a wild SIGSEGV prints nothing of ours, so
    // its presence proves the allocator aborted deliberately rather than handing
    // NULL to a generated store (#697).
    assert!(
        stderr.contains("out of memory"),
        "expected a clean 'out of memory' abort, not a crash; stdout={stdout:?} stderr={stderr:?}"
    );
    // The program never reaches its own output.
    assert!(
        !stdout.contains("100000000"),
        "the program must abort before printing; stdout={stdout:?} stderr={stderr:?}"
    );
    // Extra assurance on Unix: the process died by SIGABRT (6, from abort()), never
    // SIGSEGV (11) — the exact wild nil-deref #697 converts into a clean abort.
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = out.status.signal() {
            assert_ne!(
                sig, 11,
                "OOM must not be a SIGSEGV; stdout={stdout:?} stderr={stderr:?}"
            );
            assert_eq!(
                sig, 6,
                "OOM should abort via SIGABRT; got signal {sig}; stdout={stdout:?} stderr={stderr:?}"
            );
        }
    }
}

/// Reclamation: a program that allocates far more total garbage than the heap
/// cap, but keeps only a tiny live set, must complete within the cap — which is
/// only possible if the collector reclaims the unreachable objects and reuses
/// their space. Without collection the mapped heap would grow past the cap and
/// the runtime would abort. This is the "collection actually frees garbage"
/// guarantee that a tracing collector provides for any unreachable subgraph,
/// cycles included (user-level cycle literals await `None`/struct-field
/// mutation front-end support, so are not expressed here).
#[test]
fn immix_reclaims_unreachable_garbage() {
    // ~300k short-lived 3-element lists (+ their data buffers) = tens of MB
    // allocated in total; the live set is just the loop counter. (Kept under the
    // pre-existing dynamic-alloca-in-long-loops stack-overflow ceiling, which is
    // a front-end codegen issue unrelated to the GC.)
    let src = "def main():\n    \
                   auto n = 0\n    \
                   for i in range(0, 300000):\n        \
                       auto xs = [i, i, i]\n        \
                       n = n + xs[0]\n    \
                   print(n)\n";
    // 24 MiB mapped cap: the ~30 MB of total garbage cannot fit without the
    // collector reclaiming and reusing freed blocks; a working collector
    // plateaus near the live set + one threshold, well under the cap.
    let (ok, stdout, stderr) = run_capped(src, 24 * 1024 * 1024);
    assert!(
        ok,
        "capped program should complete via collection; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "44999850000",
        "stdout={stdout:?} stderr={stderr:?}"
    );
}

/// Reclamation across a parked coroutine: `main` churns garbage under a cap
/// while two workers are parked on an unbuffered channel holding heap strings.
/// Completing within the cap proves the churned garbage is reclaimed AND the
/// parked coroutines' live strings are retained precisely (they print correctly).
#[test]
fn immix_reclaims_with_parked_coroutines() {
    let src = "def worker(channel[str] ch, str msg):\n    ch <- msg\n\n\
               def main():\n    \
                   auto ch = channel[str]()\n    \
                   spawn worker(ch, \"kept\")\n    \
                   spawn worker(ch, \"kept\")\n    \
                   auto n = 0\n    \
                   for i in range(0, 300000):\n        \
                       auto xs = [i, i, i]\n        \
                       n = n + xs[0]\n    \
                   auto a = <-ch\n    \
                   auto b = <-ch\n    \
                   print(a)\n    \
                   print(b)\n";
    let (ok, stdout, stderr) = run_capped(src, 24 * 1024 * 1024);
    assert!(
        ok,
        "capped program with parked coroutines should complete; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(stdout.trim_end(), "kept\nkept");
}

/// Reclamation of monomorphized generic instances (I#154, D-0064). A loop
/// churns far more pointer-bearing generic heap objects (`Optional[str]`,
/// `Pair[int64, str]`) than the heap cap, keeping only a tiny live set.
/// Completing within the cap requires the collector to reclaim them — which it
/// can do correctly only if each monomorphized instance's `ZapTypeDesc` pointer
/// map is right (the "GC metadata is free" theorem: a wrong map would mis-trace
/// the `str` field or follow the `i64` field as a pointer and crash/corrupt).
#[test]
fn immix_reclaims_generic_instances() {
    let src = "struct Pair[A, B]:\n    A first\n    B second\n\n\
               def main():\n    \
                   auto n = 0\n    \
                   for i in range(0, 300000):\n        \
                       Pair[int64, str] p = Pair(i, \"payload\")\n        \
                       Optional[str] o = Optional.Some(p.second)\n        \
                       Optional[int64] q = Optional.Some(p.first)\n        \
                       if o.is_some():\n            \
                           n = n + q.unwrap()\n    \
                   print(n)\n";
    let (ok, stdout, stderr) = run_capped(src, 24 * 1024 * 1024);
    assert!(
        ok,
        "capped generic-churn program should complete via collection; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "44999850000",
        "stdout={stdout:?} stderr={stderr:?}"
    );
}

/// Compile and run `src` with no heap cap; return (success, stdout, stderr).
fn run(src: &str) -> (bool, String, String) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1_000_000);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("zapgc-test-{}-{}", std::process::id(), seq));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("prog{}_{}.zap", std::process::id(), seq));
    std::fs::write(&path, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zapc"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run zapc");
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Finalizers (ticket #92): a registered finalizer must run when its object is
/// collected, exactly once. The `__gc_finalizer_selftest()` runtime hook
/// registers an incrementing stand-in finalizer on 64 unreachable objects,
/// forces two collections, and returns how many finalizers ran — 64 iff the
/// precise collector's post-mark finalizer queue runs each exactly once (no
/// miss, no double-run). This is the Immix parity for the Boehm finalizer that
/// DECREFs a `ZapPy` wrapper's CPython reference; a stand-in counter stands in
/// for `Py_DECREF` because the v1 Python interop gives a real decref no
/// deterministic observable effect (explained in the PR).
#[test]
fn immix_runs_finalizers_once_each() {
    let src = "def main():\n    print(__gc_finalizer_selftest())\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "finalizer self-test should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "64",
        "stdout={stdout:?} stderr={stderr:?}"
    );
}

/// C FFI handle rooting (FFI-3 / #543, docs/design/c-ffi.md §2.2 Rules 1+2): a
/// Zap pointer C retains across a safepoint is registered with `zap_ffi_root`,
/// which keeps it live AND pinned. `runtime._ffi_root_selftest()` roots a fresh
/// GC string, drops the only Zap reference, forces a collection, and confirms the
/// rooted object survived and stayed readable at the SAME address (the precise
/// moving collector marked it in place via the FFI pin pass, so C's raw pointer
/// never dangled); then it unroots and collects again. Returns 1 on success.
/// Immix-only: the precise collector would reclaim an un-rooted object here (under
/// Boehm the C-local reference is conservatively scanned, so the test proves
/// nothing), making this the meaningful parity gate for the handle contract.
#[test]
fn immix_ffi_root_handle_survives_gc() {
    let src = "def main():\n    print(runtime._ffi_root_selftest())\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "FFI root self-test should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "1",
        "rooted handle must survive a collection, pinned in place and intact; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}

/// C FFI finalizer-based resource release (FFI-3 / #543, §5 — the `Conn`→`PQfinish`
/// pattern): a Zap wrapper for a C resource registers a finalizer (the shipped
/// ticket-#92 mechanism) that frees the C resource when the wrapper becomes
/// unreachable, exactly once. `runtime._ffi_finalizer_selftest()` registers a
/// counting finalizer on a fresh wrapper, drops it, forces two collections, and
/// returns the run count — 1 iff the resource is released once and never
/// double-freed. Immix-only (deterministic prompt collection of the unreachable
/// wrapper); under Boehm's conservative scan collection is not guaranteed prompt.
#[test]
fn immix_ffi_finalizer_frees_resource_once() {
    let src = "def main():\n    print(runtime._ffi_finalizer_selftest())\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "FFI finalizer self-test should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "1",
        "an FFI resource finalizer must run exactly once; stdout={stdout:?} \
         stderr={stderr:?}"
    );
}

/// C FFI handle generation-tag / ABA safety (FFI-4 / #544, docs/design/c-ffi.md
/// §5): the releasable root table is dynamically grown and its ids are
/// generation-tagged, so a STALE id (whose slot was released and reused by a later
/// `ffi.root`) or a DOUBLE release never frees the slot's current occupant.
/// `runtime._ffi_aba_selftest()` roots A, releases it (slot freed, generation
/// bumped), double-releases the same id, roots B into the reused slot, then
/// unroots A's stale id and a never-issued id — B must still be rooted after a
/// collection. Returns 1 on success. This is the UAF-closing invariant the
/// dynamic+tagged table exists for.
#[test]
fn immix_ffi_handle_generation_tag_is_aba_safe() {
    let src = "def main():\n    print(runtime._ffi_aba_selftest())\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "FFI ABA self-test should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "1",
        "a stale/double unroot must never free a reused slot's occupant; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}

/// C FFI atomic-leaf non-scan (FFI-4 / #544, §5 "Atomic buffers"): a leaf buffer
/// handed to C holds no Zap pointers and is allocated so the precise marker never
/// scans it — so a pointer-shaped word C writes into it is not falsely retained.
/// `runtime._ffi_leaf_selftest()` plants the address of a finalizer-registered
/// object in a pinned leaf, drops the only real reference, and collects: the
/// object must be reclaimed (finalizer fires), proving the leaf was not followed.
/// Returns 1 on success. Immix-only (the precise collector is what must skip the
/// leaf; Boehm scans conservatively and collection is not prompt).
#[test]
fn immix_ffi_atomic_leaf_is_not_scanned() {
    let src = "def main():\n    print(runtime._ffi_leaf_selftest())\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "FFI leaf self-test should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "1",
        "a pointer-shaped word in an atomic leaf must not retain its pointee; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}

/// C FFI `ffi.on_finalize` (FFI-4 / #544, §5 "C -> Zap (C owns)"): a C free
/// function registered as a wrapper's finalizer runs exactly once, with the
/// correct `raw` resource pointer, when the wrapper is collected.
/// `runtime._ffi_onfinalize_selftest()` registers a counting C free shim via the
/// shipped `zap_ffi_on_finalize` path, drops the wrapper, forces two collections,
/// and returns 1 iff the shim ran once with the expected raw value. Immix-only
/// (deterministic prompt collection of the unreachable wrapper).
#[test]
fn immix_ffi_on_finalize_runs_c_free_once() {
    let src = "def main():\n    print(runtime._ffi_onfinalize_selftest())\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "FFI on_finalize self-test should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "1",
        "ffi.on_finalize must run the C free fn exactly once with the right raw; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}

/// C FFI numeric-`array` pin stability (#2237, docs/design/c-ffi.md §4/§5): a
/// `with pin(array[T])` borrows the array's OWN contiguous element buffer (no
/// copy) and pins it in place, so a C library may read AND write it and its
/// address is stable across a collection. `runtime._ffi_array_pin_selftest()`
/// borrows a contiguous `array[f64]`, writes through the borrowed pointer, forces
/// a collection (which the precise Immix evacuator would use to relocate an
/// unpinned buffer), and returns 1 iff the data base is unchanged and still holds
/// the written values. Immix-only: Boehm is non-moving, so the move invariant is
/// vacuous there (the user-facing borrow is covered for both collectors by the
/// deterministic `ffi_array` golden).
#[test]
fn immix_ffi_array_pin_is_stable_across_gc() {
    let src = "def main():\n    print(runtime._ffi_array_pin_selftest())\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "FFI array pin self-test should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "1",
        "a pinned numeric-array buffer must stay at a stable address and intact \
         (C write-through visible) across a collection; stdout={stdout:?} \
         stderr={stderr:?}"
    );
}

/// C FFI errno capture no-clobber (FFI-5 / #545, docs/design/c-ffi.md §8): the
/// checked wrapper reads errno in the instruction gap BEFORE `zap_exitsyscall`,
/// which clobbers thread-local errno (it waits out a GC and may hand off the P).
/// `runtime._ffi_errno_capture_selftest()` reproduces the exact lowering sequence
/// — entersyscall; <C sets errno=ENOENT>; zap_errno_read; exitsyscall — then
/// deterministically stamps errno with a garbage sentinel (modelling exitsyscall's
/// worst case) and returns 1 iff the CAPTURED value is still ENOENT. This is the
/// runtime half of the guarantee; the ZIR golden (`ffi_checked_545`) proves the
/// generated code positions the read before exitsyscall. Collector-agnostic, but
/// gated here with the other FFI self-tests.
#[test]
fn immix_ffi_errno_capture_survives_clobber() {
    let src = "def main():\n    print(runtime._ffi_errno_capture_selftest())\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "FFI errno-capture self-test should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "1",
        "a captured errno must survive the clobber exitsyscall can inflict after \
         the capture point; stdout={stdout:?} stderr={stderr:?}"
    );
}

/// #586 (residual after #583/#584): the heap-pointer (`str`) fields of a by-value
/// `value struct` held across a collection must stay rooted. Such an aggregate
/// lives in a stack *spill* slot (the D-0051 param/ret spill); its interior `str`
/// pointers are covered by neither the direct SSA roots nor #584's reference-local
/// roots, so before the fix the collector reclaimed them and a later field read
/// dereferenced freed/overwritten memory (SIGSEGV in `zap_str_len`, or a spurious
/// "reclaimed" mismatch once the freed block was reused).
///
/// The tight heap cap forces repeated collections AND block reuse, so a reclaimed
/// field is overwritten and the read deterministically fails when unrooted. The
/// program must instead run to completion — the collector traces the spill's
/// `str` fields in place via the struct's precise descriptor.
#[test]
fn immix_keeps_value_struct_pointer_fields_across_gc() {
    let src = r#"value struct Options:
    str host
    str username
    str password
    str database

def make_options(int64 generation) -> Options:
    return Options(
        host="host-" + str(generation),
        username="user-" + str(generation),
        password="pw-" + str(generation),
        database="db-" + str(generation),
    )

def churn():
    for i in range(0, 20000):
        auto garbage = [str(i), str(i + 1)]
    gc.collect()

def snapshot_options(Options opts, int64 generation):
    if opts.host != "host-" + str(generation):
        raise ValueError("host reclaimed: " + opts.host)
    if opts.username != "user-" + str(generation):
        raise ValueError("username reclaimed: " + opts.username)
    if opts.password != "pw-" + str(generation):
        raise ValueError("password reclaimed: " + opts.password)
    if opts.database != "db-" + str(generation):
        raise ValueError("database reclaimed: " + opts.database)

def main():
    auto config = make_options(0)
    for round in range(0, 4):
        churn()
        snapshot_options(config, 0)
    print("value-struct str fields survive collection")
"#;
    // 8 MiB cap: freed blocks are recycled for the next round's garbage, so a
    // reclaimed `str` field is overwritten before it is read.
    let (ok, stdout, stderr) = run_capped(src, 8 * 1024 * 1024);
    assert!(
        ok,
        "value-struct pointer fields must survive collection; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "value-struct str fields survive collection",
        "stdout={stdout:?} stderr={stderr:?}"
    );
}

/// Cross-thread root clobber (residual after #583/#584/#586, the redis #50
/// blocker): a live HEAP object held only by the main thread's shadow chain must
/// survive a collection that is triggered while the main thread is blocked inside
/// the runtime (here a `scope:` join).
///
/// The main OS thread runs top-level Zap but is not a coroutine (no `G`), so when
/// it parks it flushes its shadow-stack head into a slot the collector reads. The
/// bug: that slot was a single shared global written by EVERY non-`M` thread
/// (`cur_m == NULL`), not just the main thread. The per-`scope(timeout=...)`
/// deadline helper threads — like the netpoller and other blocking-syscall
/// helpers — run off any scheduler `M`, never push a shadow frame, and flush a
/// NULL head. One of them overwriting the main thread's flushed chain between the
/// flush and the collector's read dropped the main thread's roots, so a heap
/// `Fixture` (and its nested heap `Options` with `str` fields) held by `main`
/// across the join was reclaimed; the next field read hit freed/zeroed memory
/// (SIGSEGV at a small/near-null offset, or a spurious "reclaimed" mismatch once
/// the block was reused). The fix stores each thread's flushed head in its own
/// mutator node so a helper thread's NULL head is inert.
///
/// The workers open `scope(timeout=...)` blocks (spawning the `cur_m == NULL`
/// deadline threads) WHILE `main` is parked on the outer join, and churn under a
/// tight cap to force a collection in that window — deterministically reclaiming
/// the fixture when its root is clobbered. No network is needed: a timed scope
/// alone reproduces the shared-slot overwrite that redis #50 hit via its socket
/// I/O helper threads. The program must instead run to completion with every
/// nested `str` field intact.
#[test]
fn immix_keeps_main_thread_roots_across_cross_thread_collection() {
    let src = r#"struct Options:
    str host
    str username
    str password
    str database

struct Fixture:
    Options config
    str prefix

def make_fixture() -> Fixture:
    auto opts = Options(
        host="127.0.0.1",
        username="user-name",
        password="pass-word",
        database="db-name",
    )
    return Fixture(config=opts, prefix="zap-redis-test:")

def worker():
    auto r = 0
    while r < 6:
        # Each timed scope spawns a deadline helper thread that runs off any
        # scheduler M (cur_m == NULL) and flushes its empty shadow head while the
        # main coroutine is blocked on the outer scope join below.
        scope(timeout=30000):
            auto k = 0
            while k < 3000:
                auto garbage = [str(k), str(k + 1), str(k + 2)]
                k = k + 1
        r = r + 1

def pooling(Fixture f):
    auto cfg = f.config
    cfg.username = "pool-worker"
    scope:
        for i in range(0, 16):
            spawn worker()

def snapshot(Fixture f):
    if f.config.host != "127.0.0.1":
        raise ValueError("host reclaimed: " + f.config.host)
    if f.config.password != "pass-word":
        raise ValueError("password reclaimed: " + f.config.password)
    if f.config.database != "db-name":
        raise ValueError("database reclaimed: " + f.config.database)
    if f.prefix != "zap-redis-test:":
        raise ValueError("prefix reclaimed: " + f.prefix)

def main():
    auto f = make_fixture()
    for round in range(0, 4):
        pooling(f)
        snapshot(f)
    print("main-thread heap roots survive cross-thread collection")
"#;
    // 8 MiB cap: the workers churn far more than the cap between joins, forcing a
    // collection while `main` is parked on the join and a helper thread has
    // flushed its NULL head — reclaiming the unrooted fixture before the fix.
    let (ok, stdout, stderr) = run_capped(src, 8 * 1024 * 1024);
    assert!(
        ok,
        "main-thread heap roots must survive a cross-thread collection; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "main-thread heap roots survive cross-thread collection",
        "stdout={stdout:?} stderr={stderr:?}"
    );
}

/// Module-global reassignment roots only the CURRENT value (#663, epic #661). A
/// mutable module-level pointer global is reassigned to a fresh large list each
/// round under a heap cap. The slot is a single permanent root that the
/// collector reads move-aware every cycle (`zap_process_slot`), so once a round
/// overwrites the slot the previous round's list is unreachable and reclaimed —
/// the peak plateaus near one live list plus the GC threshold. If reassignment
/// left the old target stale-rooted, every round's list would be retained and
/// the accumulated garbage would blow the cap and abort. Completing within the
/// cap is the deterministic, Immix-only signal that the write path keeps the
/// root tracking the live value with no stale rooting. (Boehm scans the data
/// segment conservatively and is exercised by the behavior-identical dual-leg
/// goldens instead.)
#[test]
fn immix_module_global_reassignment_roots_only_current_value() {
    // 30 rounds × a 60k-element `list[int64]` (~480 KiB of data each). All 30
    // retained would be ~14 MiB, well past the 8 MiB cap; only the current one
    // kept (plus the 4 MiB threshold) stays comfortably under it.
    let src = "list[int64] g = [0]\n\
               def main():\n    \
                   for r in range(0, 30):\n        \
                       list[int64] big = []\n        \
                       for i in range(0, 60000):\n            \
                           big.append(i)\n        \
                       g = big\n    \
                   print(len(g))\n";
    let (ok, stdout, stderr) = run_capped(src, 8 * 1024 * 1024);
    assert!(
        ok,
        "reassigning a module global must drop the prior value so it is reclaimed; \
         stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "60000",
        "the global holds exactly the last-assigned list; stdout={stdout:?} stderr={stderr:?}"
    );
}

/// #568 (D-0144): a function whose shadow frame is SKIPPED because it is provably
/// GC-free must stay correct — and must not deadlock the collector — when a
/// collection fires while it is on the stack.
///
/// `fib` holds no managed reference on any path, so codegen emits no shadow frame
/// and (being loopless) a single entry safepoint poll. Here one coroutine calls
/// the frame-skipped `fib` in a hot loop while a sibling churns the heap under a
/// cap and forces `gc.collect()`, so stop-the-world repeatedly overlaps the
/// frame-skipped frames deep in recursion. Two properties are proven at once:
///   * LIVENESS — the compute coroutine still reaches a safepoint (its entry /
///     back-edge polls), so STW does not hang waiting for it to park; a dropped
///     poll would hang and trip the harness timeout.
///   * SAFETY — a frame-skipped function holds no root, so a collection (and, for
///     the moving collector, relocation) during it cannot miss a root or hand
///     back a stale pointer. The printed total is the unique correct value under
///     every collection interleaving — no timing or heap-byte assertion.
#[test]
fn immix_frame_skipped_fn_safe_across_collections() {
    let src = "\
def fib(int64 n) -> int64:
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

def churn(channel[int64] ch):
    list[int64] keep = []
    for i in range(0, 60000):
        auto garbage = [i, i + 1, i + 2]
        if i % 1000 == 0:
            gc.collect()
        if i % 5000 == 0:
            keep.append(i)
    auto acc = 0
    for v in keep:
        acc = acc + v
    ch <- acc

def compute(channel[int64] ch):
    auto total = 0
    for i in range(0, 300):
        total = total + fib(20)
    ch <- total

def main():
    auto a = channel[int64]()
    auto b = channel[int64]()
    spawn churn(a)
    spawn compute(b)
    auto ca = <-a
    auto cb = <-b
    print(cb)
";
    let (ok, stdout, stderr) = run_capped(src, 16 * 1024 * 1024);
    assert!(
        ok,
        "a frame-skipped GC-free function under concurrent stop-the-world must \
         complete without hanging or crashing; stdout={stdout:?} stderr={stderr:?}"
    );
    // fib(20) = 6765; 300 * 6765 = 2029500 — the unique correct result, invariant
    // to how many collections overlap the frame-skipped recursion.
    assert_eq!(
        stdout.trim_end(),
        "2029500",
        "frame-skipped recursion must compute the correct result across \
         collections; stdout={stdout:?} stderr={stderr:?}"
    );
}

// --- gc.stats() figures: single snapshot, free excludes allocated/reserved ---
// (#2080). These run under the precise Immix collector (where the bug lived:
// everything allocated-but-not-yet-swept, and all arena reservations, were
// reported as `free`). They assert RELATIONS between the MemStats fields, never
// exact byte counts (acceptance: byte counts are allocation-dependent). The
// cross-collector invariants that must also hold on Boehm live in the ordinary
// golden `gc_stats_consistency` (CI collector matrix).

/// Before the first collection, a live set of ~1000 small strings (well under
/// the 4 MiB initial trigger) must NOT be reported as free. Pre-#2080,
/// `live_bytes` was 0 and `free_bytes == heap_bytes` however much was allocated,
/// because free was computed as `heap - live` and `live` is only assigned by the
/// sweep. The fix counts bytes handed to mutators since the last collection as
/// used, so `free_bytes < heap_bytes` once anything is allocated.
#[test]
fn immix_stats_allocations_before_first_collection_are_not_free() {
    let src = "import gc\n\
               def main():\n    \
                   list[str] keep = []\n    \
                   for i in range(0, 1000):\n        \
                       keep.append(\"item-\" + str(i))\n    \
                   auto m = gc.stats()\n    \
                   print(m.gc_count, m.live_bytes, m.free_bytes < m.heap_bytes)\n    \
                   print(len(keep))\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "program should run; stdout={stdout:?} stderr={stderr:?}"
    );
    // No collection yet (gc_count 0), nothing swept so live is 0, but the 1000
    // live strings are accounted as used, so free is strictly below heap.
    assert_eq!(
        stdout.trim_end(),
        "0 0 True\n1000",
        "allocations before the first collection must not be reported free; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}

/// After an explicit collection the fields stay mutually consistent from one
/// snapshot: a non-empty live set is counted as live (not free), a collection is
/// recorded, and `live + free <= heap` with each term within the heap.
#[test]
fn immix_stats_after_collection_are_consistent() {
    let src = "import gc\n\
               def main():\n    \
                   list[str] keep = []\n    \
                   for i in range(0, 20000):\n        \
                       keep.append(\"payload-\" + str(i))\n    \
                   gc.collect()\n    \
                   auto m = gc.stats()\n    \
                   print(m.gc_count >= 1)\n    \
                   print(m.live_bytes > 0)\n    \
                   print(m.heap_bytes >= m.live_bytes)\n    \
                   print(m.heap_bytes >= m.free_bytes)\n    \
                   print(m.live_bytes + m.free_bytes <= m.heap_bytes)\n    \
                   print(len(keep))\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "program should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "True\nTrue\nTrue\nTrue\nTrue\n20000",
        "post-collection snapshot must be self-consistent; stdout={stdout:?} stderr={stderr:?}"
    );
}

/// Reserved arena memory must not appear in `free_bytes` (#2080 repro 2). An
/// 8 MiB arena holds a 4 MiB buffer; the reserved regions count towards
/// `heap_bytes` but the sweep never adds them to `live`, so pre-fix they fell
/// into `free`. After the fix the open arena's reservation is excluded from
/// free, and closing the arena returns that memory, so free grows.
#[test]
fn immix_stats_open_arena_is_not_free_closed_arena_returns() {
    let src = "import gc\n\
               def main():\n    \
                   int64 free_open = 0\n    \
                   with arena(size=8388608) as a:\n        \
                       auto buf = a.alloc(bytes, 4194304)\n        \
                       gc.collect()\n        \
                       auto m = gc.stats()\n        \
                       free_open = m.free_bytes\n        \
                       print(m.free_bytes >= 8388608, m.live_bytes >= 8388608)\n        \
                       print(len(buf))\n    \
                   gc.collect()\n    \
                   auto m2 = gc.stats()\n    \
                   print(m2.free_bytes >= free_open)\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "program should run; stdout={stdout:?} stderr={stderr:?}"
    );
    // Open arena: its 8 MiB reservation is NOT free, and the buffer is not live
    // marked data (arena blocks are skipped by the sweep) -> both False. After
    // the arena closes, the pooled regions return to the free pool, so free does
    // not shrink.
    assert_eq!(
        stdout.trim_end(),
        "False False\n4194304\nTrue",
        "reserved arena memory must be excluded from free; stdout={stdout:?} stderr={stderr:?}"
    );
}

/// A large (LOS) object that is live across a collection is counted in
/// `live_bytes`, not `free_bytes`, and the byte fields stay consistent from the
/// single snapshot. The list is used (`len`) AFTER the collection, so it is
/// provably reachable at the collection and the precise collector must retain
/// it — this is the robust large-object leg (whether a *released* object is
/// reclaimed by a given collection is a precise-GC rooting/timing property, not
/// a stats-consistency one, so it is not asserted here).
#[test]
fn immix_stats_large_object_counted_in_live_not_free() {
    // 1 Mi int64 = an 8 MiB backing buffer, a single large object.
    let src = "import gc\n\
               def main():\n    \
                   list[int64] big = [0 for _ in range(0, 1048576)]\n    \
                   gc.collect()\n    \
                   auto m = gc.stats()\n    \
                   print(m.live_bytes >= 8000000)\n    \
                   print(m.free_bytes < m.heap_bytes)\n    \
                   print(m.live_bytes + m.free_bytes <= m.heap_bytes)\n    \
                   print(len(big))\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "program should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "True\nTrue\nTrue\n1048576",
        "a live large object must be in live_bytes, not free_bytes; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}

/// Under concurrent allocation by several coroutines, every `gc.stats()`
/// snapshot must stay internally consistent: `free + live <= heap`, each term
/// non-negative and within the heap. Pre-#2080 the three byte fields were read
/// from three separate `zap_gc_stats` calls, so a collection or a concurrent
/// allocation between them could break `live + free <= heap`; the single-call
/// snapshot cannot.
#[test]
fn immix_stats_single_snapshot_under_concurrent_allocation() {
    let src = "import gc\n\
               def churn(channel[int64] done):\n    \
                   auto n = 0\n    \
                   for i in range(0, 200000):\n        \
                       auto xs = [i, i, i]\n        \
                       n = n + xs[0]\n    \
                   done <- n\n\n\
               def main():\n    \
                   auto d1 = channel[int64]()\n    \
                   auto d2 = channel[int64]()\n    \
                   spawn churn(d1)\n    \
                   spawn churn(d2)\n    \
                   auto ok = True\n    \
                   for _ in range(0, 500):\n        \
                       auto m = gc.stats()\n        \
                       if m.live_bytes < 0 or m.free_bytes < 0 or m.heap_bytes < 0:\n            \
                           ok = False\n        \
                       if m.live_bytes + m.free_bytes > m.heap_bytes:\n            \
                           ok = False\n        \
                       if m.live_bytes > m.heap_bytes or m.free_bytes > m.heap_bytes:\n            \
                           ok = False\n    \
                   auto a = <-d1\n    \
                   auto b = <-d2\n    \
                   print(ok)\n    \
                   print(a == b)\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "program should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "True\nTrue",
        "every snapshot under concurrent allocation must be consistent; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}

// --- automatic-collection control (#2082): disable/enable/isenabled/get_count ---
// The behaviour shared by both collectors (idempotency, isenabled round trip,
// get_count, explicit collect while disabled) is covered by the ordinary golden
// `gc_collection_control` (CI collector matrix). These Immix-only tests pin the
// precise-collector-specific guarantee the golden cannot see: `gc.disable()`
// actually SUPPRESSES automatic (safepoint-driven) collection, and `gc.enable()`
// resumes it.

/// With automatic collection disabled, churning far more garbage than the 4 MiB
/// trigger must NOT run a single collection (the allocator never arms the
/// safepoint). Re-enabling, then churning more, lets a collection fire again.
/// The live set stays tiny throughout, so the disabled phase's mapped heap is
/// bounded (tens of MiB) and the test does not depend on a cap.
#[test]
fn immix_disable_suppresses_automatic_collection_enable_resumes() {
    let src = "import gc\n\
               def main():\n    \
                   gc.disable()\n    \
                   auto n = 0\n    \
                   for i in range(0, 300000):\n        \
                       auto g = [i, i, i]\n        \
                       n = n + g[0]\n    \
                   auto during = gc.stats().gc_count\n    \
                   gc.enable()\n    \
                   for j in range(0, 300000):\n        \
                       auto g2 = [j, j, j]\n        \
                       n = n + g2[0]\n    \
                   auto after = gc.stats().gc_count\n    \
                   print(during)\n    \
                   print(after >= 1)\n    \
                   print(n >= 0)\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "program should run; stdout={stdout:?} stderr={stderr:?}"
    );
    // No automatic collection while disabled, then collection resumes once
    // re-enabled and the trigger is crossed again.
    assert_eq!(
        stdout.trim_end(),
        "0\nTrue\nTrue",
        "disable must suppress automatic collection and enable must resume it; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}

/// An explicit `gc.collect()` runs even while automatic collection is disabled
/// (the precise leg of the cross-collector guarantee): the cycle count rises and
/// the since-collection counter resets, while `isenabled()` stays false.
#[test]
fn immix_explicit_collect_runs_while_disabled() {
    let src = "import gc\n\
               def main():\n    \
                   gc.disable()\n    \
                   list[str] keep = []\n    \
                   for i in range(0, 50000):\n        \
                       keep.append(\"g-\" + str(i))\n    \
                   auto pending = gc.get_count() > 0\n    \
                   auto before = gc.stats().gc_count\n    \
                   gc.collect()\n    \
                   auto after = gc.stats().gc_count\n    \
                   print(pending)\n    \
                   print(before)\n    \
                   print(after >= 1)\n    \
                   print(gc.get_count() < 1000000)\n    \
                   print(gc.isenabled())\n    \
                   print(len(keep))\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "program should run; stdout={stdout:?} stderr={stderr:?}"
    );
    // Something pending before; no auto collection yet (before == 0); the
    // explicit collect runs (after >= 1) and resets the counter; still disabled.
    assert_eq!(
        stdout.trim_end(),
        "True\n0\nTrue\nTrue\nFalse\n50000",
        "explicit collect must run while disabled without re-enabling; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}

/// Concurrent disable/enable from several coroutines, interleaved with heavy
/// allocation, must neither crash, deadlock a stop-the-world, nor corrupt the
/// flag: the program completes and the collector still works. (Flat flag,
/// last-writer-wins — no nesting count to unbalance.)
#[test]
fn immix_concurrent_disable_enable_is_safe() {
    let src = "import gc\n\
               def toggler(channel[int64] done):\n    \
                   for i in range(0, 2000):\n        \
                       gc.disable()\n        \
                       gc.enable()\n    \
                   done <- 1\n\n\
               def main():\n    \
                   auto d1 = channel[int64]()\n    \
                   auto d2 = channel[int64]()\n    \
                   spawn toggler(d1)\n    \
                   spawn toggler(d2)\n    \
                   auto n = 0\n    \
                   for i in range(0, 300000):\n        \
                       auto g = [i, i, i]\n        \
                       n = n + g[0]\n    \
                   auto a = <-d1\n    \
                   auto b = <-d2\n    \
                   gc.enable()\n    \
                   print(a + b)\n    \
                   print(gc.isenabled())\n    \
                   print(n >= 0)\n";
    let (ok, stdout, stderr) = run(src);
    assert!(
        ok,
        "program should run; stdout={stdout:?} stderr={stderr:?}"
    );
    assert_eq!(
        stdout.trim_end(),
        "2\nTrue\nTrue",
        "concurrent disable/enable must be safe and leave the flag consistent; \
         stdout={stdout:?} stderr={stderr:?}"
    );
}
