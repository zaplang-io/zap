//! Source-contract tests over the embedded C runtime TEXT (core runtime: GC,
//! scheduler, coroutines, netpoller, preemption) and the runtime-fragment manifest.
//! They inspect the private `RUNTIME_C` / `RUNTIME_GC_C` consts, so they live beside
//! codegen (same crate), not in `tests/` (which sees only the public API). Split out
//! of the `lib.rs` crate root (#1025). See crates/codegen/FOLDER_ARCHITECTURE.md.

use super::*;

/// Drift guard for the runtime-fragment manifest (host-only, no LLVM). Asserts
/// three ways that the on-disk `src/runtime/` tree, `RUNTIME_FRAGMENTS`, and the
/// `#include`s in `zaprt.c` all agree, so a fragment can never half-land and
/// fail only in full/arm64 CI or `zap test --doc`:
///   1. every file under `src/runtime/` has a manifest row (added a file,
///      forgot the manifest → embed/write/hash would silently skip it);
///   2. every `.inc.c` manifest row is reachable from `zaprt.c` — `#include`d
///      by it directly, or by an already-reachable `.inc.c` fragment through a
///      path relative to that fragment's folder (embedded but never compiled
///      into the TU otherwise);
///   3. every `#include "runtime/…"` in `zaprt.c`, and every `.inc.c` include
///      inside a fragment, has a manifest row (compiled
///      but never written beside `zaprt.c` → a compile failure only where `cc`
///      actually runs).
///
/// Also checks every manifest text is non-empty.
#[test]
fn runtime_manifest_matches_disk_and_includes() {
    use std::collections::BTreeSet;

    let src_runtime = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime");

    // On-disk fragment files, as manifest-style relative paths ("runtime/..").
    let mut on_disk: BTreeSet<String> = BTreeSet::new();
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut BTreeSet<String>) {
        for e in std::fs::read_dir(dir)
            .expect("read_dir src/runtime")
            .flatten()
        {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else {
                let rel = p
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(format!("runtime/{rel}"));
            }
        }
    }
    walk(&src_runtime, &src_runtime, &mut on_disk);

    let manifest_paths: BTreeSet<String> = runtime_manifest::RUNTIME_FRAGMENTS
        .iter()
        .map(|f| f.path.to_string())
        .collect();

    // (1) disk ⊆ manifest.
    for f in &on_disk {
        assert!(
            manifest_paths.contains(f),
            "src/{f} exists on disk but is missing from RUNTIME_FRAGMENTS \
             (add a row in runtime_manifest.rs + its include_str! const in lib.rs)"
        );
    }
    // Manifest `runtime/` rows ⊆ disk (catches a typo'd path or a deleted file).
    for p in &manifest_paths {
        if let Some(rel) = p.strip_prefix("runtime/") {
            assert!(
                src_runtime.join(rel).is_file(),
                "RUNTIME_FRAGMENTS lists runtime/{rel} but no such file exists on disk"
            );
        }
    }

    // (2) every `.inc.c` row is reachable through the include tree rooted at
    // zaprt.c: either zaprt.c `#include "runtime/X"`s it, or an already-reachable
    // `.inc.c` fragment `#include`s it by a path relative to its own directory
    // (`os_fs.inc.c` → `"process_windows.inc.c"`, #2535). (3) every runtime/
    // include in zaprt.c, and every `.inc.c` include inside a fragment, is a
    // manifest row. Non-empty texts throughout.
    fn fragment_includes(text: &str, dir: &str) -> Vec<String> {
        text.lines()
            .filter_map(|l| l.trim().strip_prefix("#include \""))
            .filter_map(|rest| rest.strip_suffix('"'))
            .filter(|p| p.ends_with(".inc.c"))
            .map(|p| format!("{dir}{p}"))
            .collect()
    }
    let mut reachable: BTreeSet<String> = BTreeSet::new();
    let mut frontier: Vec<String> = Vec::new();
    for f in runtime_manifest::RUNTIME_FRAGMENTS {
        if RUNTIME_C.contains(&format!("#include \"{}\"", f.path))
            && reachable.insert(f.path.to_string())
        {
            frontier.push(f.path.to_string());
        }
    }
    while let Some(parent) = frontier.pop() {
        let Some(pf) = runtime_manifest::RUNTIME_FRAGMENTS
            .iter()
            .find(|f| f.path == parent)
        else {
            continue;
        };
        if !pf.path.ends_with(".inc.c") {
            continue;
        }
        let dir = &pf.path[..pf.path.rfind('/').map_or(0, |i| i + 1)];
        for child in fragment_includes(pf.text, dir) {
            assert!(
                manifest_paths.contains(&child),
                "{parent} `#include`s {child} but it has no RUNTIME_FRAGMENTS row"
            );
            if reachable.insert(child.clone()) {
                frontier.push(child);
            }
        }
    }
    for f in runtime_manifest::RUNTIME_FRAGMENTS {
        assert!(
            !f.text.is_empty(),
            "runtime fragment {} is embedded empty",
            f.path
        );
        if f.path.ends_with(".inc.c") {
            assert!(
                reachable.contains(f.path),
                "fragment {} is in the manifest but neither zaprt.c (`#include \"{}\"`) \
                 nor any included fragment `#include`s it",
                f.path,
                f.path
            );
        }
    }
    // The nested include this contract admits must stay nested: os_fs.inc.c
    // pulls the Windows process fragment in after its shared ZapPopen helpers.
    assert!(
        reachable.contains("runtime/process_windows.inc.c"),
        "runtime/process_windows.inc.c must be reachable from zaprt.c (#2535)"
    );
    for line in RUNTIME_C.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("#include \"runtime/") {
            if let Some(path) = rest.strip_suffix('"') {
                let full = format!("runtime/{path}");
                assert!(
                    manifest_paths.contains(&full),
                    "zaprt.c `#include`s {full} but it has no RUNTIME_FRAGMENTS row"
                );
            }
        }
    }
}

/// The default (non-LTO) runtime compile is `-O2` on EVERY target (the
/// aarch64 gate from #868 is gone now that I#869 is fixed in the runtime);
/// `--debug` lowers it to `-O0`. This pins the exact flags the link step
/// passes to `cc`, independent of a working toolchain (so it runs everywhere
/// codegen builds, not just where `objdump` and a C compiler are present — see
/// `crates/driver/tests/runtime_opt.rs` for the behavioural disassembly guard).
#[test]
fn runtime_opt_flag_o2_by_default_o0_with_debug() {
    assert_eq!(
        runtime_opt_flag(false),
        "-O2",
        "the default `zap build` must compile the C runtime at `-O2` on every target \
         (aarch64 included, I#869)"
    );
    assert_eq!(
        runtime_opt_flag(true),
        "-O0",
        "`zap build --debug` must compile the C runtime at `-O0`"
    );
}

/// Remove `/* ... */` and `// ...` comments from a C snippet, so a source-contract
/// test inspects CODE only (the explanatory comments legitimately name `cur_m`).
fn strip_c_comments(c: &str) -> String {
    let mut out = String::with_capacity(c.len());
    let b = c.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
        } else if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

/// I#869 tripwire. The scheduler resumes a coroutine on whichever worker M
/// picks it up, so a coroutine can PARK on one OS thread and finish on
/// another. `cur_m` is `__thread`: on aarch64, `-O2` GCC/clang materialise a
/// thread-local's address from `tpidr_el0` once and keep it in a callee-saved
/// register for the whole function, and `swapcontext` restores that register
/// on resume — so any function that reads `cur_m`, runs code that can park,
/// then "re-reads" `cur_m` silently reads the OLD thread's slot. In
/// `g_bootstrap` that made a finishing coroutine swap into another thread's
/// scheduler context (SIGSEGV / stack smashing). x86_64 executables happen to
/// reload `%fs:cur_m` every time, so only an aarch64 (or `-fPIC` x86) build
/// shows it; this pins the source-level contract on every host: after the
/// coroutine body (`g_entry_fn(g)`) returns, `g_bootstrap` must not touch the
/// `cur_m` thread-local again — it takes the resuming M from the `G`
/// (`g->run_m`, set by `switch_to_g`), which is not TLS-addressed.
#[test]
fn g_bootstrap_does_not_reread_cur_m_after_the_coroutine_body() {
    let src = RUNTIME_C;
    let start = src
        .find("static void g_bootstrap(void) {")
        .expect("g_bootstrap must exist in zaprt.c");
    let body_end = start + src[start..].find("\n}\n").expect("g_bootstrap must end");
    let body = strip_c_comments(&src[start..body_end]);
    let call = body
        .find("g_entry_fn(g);")
        .expect("g_bootstrap must run the coroutine body via g_entry_fn(g)");
    let after = &body[call + "g_entry_fn(g);".len()..];
    assert!(
        !after.contains("cur_m"),
        "I#869: g_bootstrap re-reads the thread-local `cur_m` after the coroutine \
         body returned. The body may have parked and resumed on another OS thread, \
         and at -O2 on aarch64 the compiler reuses the OLD thread's `&cur_m` — read \
         the resuming M from the G (`g->run_m`) instead. Offending tail:\n{after}"
    );
}

/// Replace every `/* ... */` and `// ...` comment in a C snippet with spaces of
/// the SAME length, so byte offsets into the result match the original source.
fn blank_c_comments(c: &str) -> String {
    let b = c.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(b.len());
            for o in &mut out[start..i] {
                if *o != b'\n' {
                    *o = b' ';
                }
            }
        } else if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            let start = i;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            for o in &mut out[start..i] {
                *o = b' ';
            }
        } else {
            i += 1;
        }
    }
    String::from_utf8(out).expect("blanking ASCII comment bytes keeps valid UTF-8")
}

/// The `[start, end)` byte ranges of the runtime's guarded libgc layer: the
/// blocks between `ZAP_GC_GUARDED_LAYER_BEGIN` and `ZAP_GC_GUARDED_LAYER_END`.
fn guarded_layer_ranges(src: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(b) = src[from..].find("ZAP_GC_GUARDED_LAYER_BEGIN") {
        let b = from + b;
        let e = src[b..]
            .find("ZAP_GC_GUARDED_LAYER_END")
            .expect("every ZAP_GC_GUARDED_LAYER_BEGIN needs a matching _END")
            + b;
        ranges.push((b, e));
        from = e;
    }
    ranges
}

/// I#888 tripwire. Under Boehm the allocator lock is a plain non-recursive
/// mutex, and the async-preemption handler may switch a coroutine away at any
/// instruction unless it is inside a no-preempt window. A coroutine preempted
/// while inside libgc keeps the lock across the switch, and the next coroutine
/// on the same OS thread then self-deadlocks in its first allocation. So every
/// libgc entry point that takes the lock must sit inside the runtime's guarded
/// layer (`ZAP_GC_GUARDED_LAYER_BEGIN/END` in zaprt.c), bracketed by
/// `zap_np_enter()` / `zap_np_leave()` — and nothing else may name the raw
/// calls. `gc.collect()` (`GC_gcollect`, which holds the lock for the whole
/// collection) was the unguarded one that hung `gc_switch_alloc_stress`.
#[test]
fn raw_libgc_calls_appear_only_inside_the_guarded_layer() {
    let src = RUNTIME_C;
    let blanked = blank_c_comments(src);
    let layers = guarded_layer_ranges(src);
    assert!(
        !layers.is_empty(),
        "I#888: zaprt.c must declare its guarded libgc layer (ZAP_GC_GUARDED_LAYER_BEGIN/END)"
    );
    let raw = [
        "GC_gcollect(",
        "GC_register_finalizer(",
        "GC_get_heap_size(",
        "GC_get_free_bytes(",
        "GC_disable(",
        "GC_enable(",
        "GC_get_bytes_since_gc(",
        "GC_MALLOC(",
        "GC_MALLOC_ATOMIC(",
        "GC_pthread_create(",
        "GC_pthread_join(",
        "GC_pthread_detach(",
        "pthread_create(",
        "pthread_detach(",
    ];
    let mut offenders = Vec::new();
    for tok in raw {
        let mut from = 0;
        while let Some(i) = blanked[from..].find(tok) {
            let at = from + i;
            from = at + tok.len();
            // Whole-identifier match only (`zap_gc_pthread_create(` is the guarded wrapper).
            let prev = blanked[..at].chars().next_back().unwrap_or(' ');
            if prev.is_ascii_alphanumeric() || prev == '_' {
                continue;
            }
            // `#define GC_pthread_create pthread_create` style shims carry no call.
            let line_start = blanked[..at].rfind('\n').map_or(0, |n| n + 1);
            if blanked[line_start..at].trim_start().starts_with('#') {
                continue;
            }
            if !layers.iter().any(|&(b, e)| at >= b && at < e) {
                let line = src[..at].matches('\n').count() + 1;
                offenders.push(format!("zaprt.c:{line}: `{tok}`"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "I#888: raw libgc / thread-create calls outside the guarded layer (they take the \
         allocator lock without a no-preempt window, so a coroutine preempted inside one \
         deadlocks the next allocation on its M). Route them through the zap_gc_* wrappers:\n{}",
        offenders.join("\n")
    );
}

/// The other half of I#888: inside the guarded layer, every function that
/// makes a raw call must open the no-preempt window BEFORE it and close it
/// AFTER it.
#[test]
fn guarded_layer_wraps_every_raw_call_in_a_no_preempt_window() {
    let src = RUNTIME_C;
    let blanked = blank_c_comments(src);
    let raw = [
        "GC_gcollect(",
        "GC_register_finalizer(",
        "GC_get_heap_size(",
        "GC_get_free_bytes(",
        "GC_disable(",
        "GC_enable(",
        "GC_get_bytes_since_gc(",
        "GC_MALLOC(",
        "GC_MALLOC_ATOMIC(",
        "GC_pthread_create(",
        "GC_pthread_join(",
        "GC_pthread_detach(",
    ];
    let mut checked = 0;
    for (b, e) in guarded_layer_ranges(src) {
        let layer = &blanked[b..e];
        // Each layer function is `static inline ... { ... }` closed by a column-0 `}`.
        for func in layer.split("static inline").skip(1) {
            let body = &func[..func.find("\n}").unwrap_or(func.len())];
            for tok in raw {
                if let Some(at) = body.find(tok) {
                    let enter = body.find("zap_np_begin(np);");
                    let leave = body.rfind("zap_np_end(np);");
                    assert!(
                        enter.is_some_and(|x| x < at) && leave.is_some_and(|x| x > at),
                        "I#888: guarded-layer function calling `{tok}` must wrap it in \
                         zap_np_begin(np); ... zap_np_end(np); (np = zap_np_slot())\n{body}"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(
        checked >= 9,
        "I#888: expected the guarded layer to wrap all 9 raw libgc entry points, saw {checked}"
    );
}

/// Body (comments stripped) of the C function whose definition starts with `sig`.
fn c_fn_body(sig: &str) -> String {
    let start = RUNTIME_C
        .find(sig)
        .unwrap_or_else(|| panic!("zaprt.c must define `{sig}`"));
    let end = start + RUNTIME_C[start..].find("\n}\n").expect("function must end");
    strip_c_comments(&RUNTIME_C[start..end])
}

/// I#889 tripwire. A coroutine that switches away publishes WHY in `g->state`
/// (`G_DEAD` / `G_PARKED` / `G_RUNNABLE`) and then calls `zap_ctx_swap`;
/// `switch_to_g` dispatches on that state when the swap returns. The span from
/// the state store to the actual switch is microseconds (PLT stub, glibc's
/// context save, an `rt_sigprocmask` syscall), and a Boehm async preemption
/// landing in it rewrites the state to `G_RUNNABLE`, so the resumed sequence
/// later swaps out with `G_RUNNING` — a state the scheduler cannot dispatch, and
/// the coroutine is lost (hang at join / a parkmu that is never released). So at
/// every swap site the no-preempt window must be raised BEFORE the state store
/// (`g_enter_switch_out`), and must NOT be cleared coroutine-side before the swap
/// (the scheduler clears it after the swap returns).
#[test]
fn every_switch_out_site_is_a_no_preempt_window_until_the_swap() {
    for sig in [
        "static void g_bootstrap(void) {",
        "static void cosched(void) {",
        "static void copreempt(void) {",
        "static void copark_impl(pthread_mutex_t *mu, Waiter *w, void (*overflow)(Waiter *)) {",
    ] {
        let body = c_fn_body(sig);
        let swap = body
            .find("zap_ctx_swap(&g->ctx, &m->sched_ctx)")
            .unwrap_or_else(|| panic!("{sig} must swap back to the scheduler"));
        let enter = body
            .find("g_enter_switch_out(g);")
            .unwrap_or_else(|| panic!("I#889: {sig} must call g_enter_switch_out(g)"));
        let state = body
            .find("g->state = G_")
            .unwrap_or_else(|| panic!("{sig} must publish its scheduler state"));
        assert!(
            enter < state && state < swap,
            "I#889: in {sig} the no-preempt window must open BEFORE the `g->state` store \
             and the store must precede the swap:\n{body}"
        );
        let span = &body[enter..swap];
        for clears in ["no_preempt = 0", "zap_np_leave()", "no_preempt--"] {
            assert!(
                !span.contains(clears),
                "I#889: {sig} must not end the no-preempt window (`{clears}`) before the \
                 swap; switch_to_g ends it once the coroutine is stopped:\n{span}"
            );
        }
    }
}

/// The companion half of I#889: the scheduler ends the window the coroutine
/// opened, right after the swap back returns (the coroutine is stopped then).
#[test]
fn switch_to_g_ends_the_switch_out_window_after_the_swap() {
    let body = c_fn_body("static void switch_to_g(M *m, G *g) {");
    let swap = body
        .find("zap_ctx_swap(&m->sched_ctx, &g->ctx)")
        .expect("switch_to_g must swap the coroutine in");
    let clear = body[swap..]
        .find("g->no_preempt = 0;")
        .expect("I#889: switch_to_g must clear g->no_preempt after the swap returns");
    // ...and before it dispatches on the state the coroutine published.
    let dispatch = body[swap..]
        .find("g->state == G_PARKED")
        .expect("switch_to_g dispatches on g->state");
    assert!(
        clear < dispatch,
        "I#889: g->no_preempt must be cleared before switch_to_g dispatches on g->state"
    );
}

/// All runtime thread-local DECLARATIONS (comments stripped), as `name` per
/// `__thread` variable, across the runtime and the Immix collector source.
fn thread_local_names() -> Vec<String> {
    let mut names = Vec::new();
    for src in [RUNTIME_C, RUNTIME_GC_C] {
        for line in strip_c_comments(src).lines() {
            let t = line.trim();
            if !t.contains("__thread") || t.starts_with('#') {
                continue;
            }
            // `[extern] [static] __thread T *name [= init];` -> `name`
            let decl = t.split('=').next().unwrap().trim_end_matches(';').trim();
            if let Some(name) = decl
                .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .next()
            {
                if !name.is_empty() {
                    names.push(name.to_string());
                }
            }
        }
    }
    names
}

/// I#891 tripwire (the stale-TLS class of I#869). A coroutine is resumed on
/// whichever OS thread picks it up; on aarch64 at `-O2` the compiler computes a
/// thread-local's ADDRESS once per function and holds it in a callee-saved
/// register that `swapcontext` restores unchanged, so any access after a park
/// (including the inlined `zap_np_lock`/`zap_np_unlock` in `chan_block`, and
/// `zap_self` in `zap_safepoint` after its cooperative preempt) touches the
/// thread the coroutine LEFT. Every runtime thread-local that coroutine code can
/// reach is therefore private (`*_tls`) and accessed only through a `noinline`
/// accessor with a volatile asm barrier (so neither GCC's nor LLVM's IPA can infer
/// it const/pure and merge calls), recomputing the thread pointer on every use.
/// A NEW `__thread` variable must be added here deliberately.
#[test]
fn runtime_thread_locals_are_reached_only_through_fresh_accessors() {
    let allowed_private = [
        (
            "zap_cur_m_tls",
            "zap_cur_m_slot",
            "#define cur_m (*zap_cur_m_slot())",
        ),
        (
            "zap_self_tls",
            "zap_self_slot",
            "#define zap_self (*zap_self_slot())",
        ),
        (
            "zap_shadow_head_tls",
            "zap_shadow_head_addr",
            "#define zap_shadow_head (*zap_shadow_head_addr())",
        ),
    ];
    // REPL-only catch state: set/read on one thread inside a single JIT call
    // (setjmp/longjmp), never across a coroutine switch.
    //
    // `zap_cb_we_registered` (FFI-6 / #546): "did the callback path register THIS
    // thread as a GC mutator?" It is read/written only at the top of
    // `zap_ffi_cb_enter` (before the Zap callback runs) and in the pthread-TSD
    // thread-exit destructor — never after a park within one function, so the
    // stale-TLS-address hazard (I#891) does not apply. A foreign callback thread
    // runs no coroutine (it is a bare `cur_m == NULL` mutator, like main) and so
    // never migrates; on a synchronous callback the M reads it straight-line
    // before running the callback. Deliberately a plain `__thread`, like the REPL
    // catch state.
    //
    // Stack-guard thread-locals (I#1896): none is reached through an address cached
    // across a coroutine park, so the stale-TLS-address hazard (I#891) does not
    // apply and they stay plain `__thread`.
    //   * `g_sig_altstack` — the per-thread signal alternate stack. Its address is
    //     handed to `sigaltstack` once at thread init; thereafter only the kernel
    //     touches it, during signal delivery on that same thread.
    //   * `zap_native_stack_floor` — the running OS thread's own stack floor, set
    //     once per thread and read in the native branch of `zap_stack_check` and in
    //     the fault handler, always for the thread it belongs to.
    //   * `zap_active_stack_limit` — the running context's stack limit. It is read
    //     once at function entry by `zap_stack_check`, before that function can
    //     park, and written by `switch_to_g` on the resuming M around the swap
    //     (both reads/writes recompute the thread pointer; it is `volatile` so the
    //     value is never cached either). No frame carries its address across a park.
    let allowed_other = [
        "zap_repl_catch",
        "zap_repl_exc",
        "zap_cb_we_registered",
        "g_sig_altstack",
        "zap_native_stack_floor",
        "zap_active_stack_limit",
    ];
    let both = format!(
        "{}\n{}",
        strip_c_comments(RUNTIME_C),
        strip_c_comments(RUNTIME_GC_C)
    );
    for name in thread_local_names() {
        assert!(
            allowed_private.iter().any(|(n, _, _)| *n == name) || allowed_other.contains(&name.as_str()),
            "I#891: new runtime `__thread` variable `{name}`: a coroutine can migrate OS threads, so \
             it must be reached only via a noinline accessor (like zap_cur_m_slot) — add it to this \
             test deliberately"
        );
    }
    for (tls, accessor, macro_def) in allowed_private {
        // The DEFINITION (`name(void) {`), not the forward declaration.
        let at = both
            .find(&format!("{accessor}(void) {{"))
            .unwrap_or_else(|| panic!("I#891: accessor `{accessor}` must be defined"));
        let head = &both[at.saturating_sub(120)..at + 260];
        assert!(
            head.contains("noinline"),
            "I#891: `{accessor}` must be `__attribute__((noinline))`:\n{head}"
        );
        assert!(
            head.contains("__asm__ __volatile__"),
            "I#891: `{accessor}` must contain a volatile asm so it is never inferred const/pure:\n{head}"
        );
        assert!(
            head.contains(tls),
            "I#891: `{accessor}` must return the address of `{tls}`:\n{head}"
        );
        assert!(
            both.contains(macro_def),
            "I#891: expected `{macro_def}` so every use recomputes the thread pointer"
        );
    }
}

/// I#891: the no-preempt bookkeeping reads the current coroutine's counter fresh.
#[test]
fn np_bookkeeping_reads_the_thread_local_fresh_on_every_call() {
    let code = strip_c_comments(RUNTIME_C);
    let at = code
        .find("int *zap_np_slot(void) {")
        .expect("zap_np_slot must be defined");
    let head = &code[at.saturating_sub(80)..at + 320];
    assert!(
        head.contains("noinline") && head.contains("__asm__ __volatile__"),
        "{head}"
    );
    for f in [
        "static void zap_np_enter(void) {",
        "static void zap_np_leave(void) {",
    ] {
        let b = code.find(f).unwrap_or_else(|| panic!("{f} must exist"));
        assert!(
            code[b..b + 120].contains("zap_np_slot()"),
            "I#891: {f} must go through zap_np_slot() (fresh thread-local read)"
        );
    }
}

/// I#891 / I#223 defense in depth: the Boehm preemption handler must not
/// switch a coroutine away unless the interrupted PC is inside the program's
/// own text — not in libgc / libc / the loader, where the allocator lock and
/// other thread-affine state live.
#[test]
fn preempt_handler_requires_the_interrupted_pc_to_be_program_text() {
    let body = c_fn_body("static void zap_preempt_handler(int sig, siginfo_t *info, void *uc) {");
    assert!(
        body.contains("zap_pc_in_program_text(uc)"),
        "I#891: zap_preempt_handler must gate copreempt() on zap_pc_in_program_text(uc):\n{body}"
    );
    let gate = body.find("zap_pc_in_program_text(uc)").unwrap();
    let swap = body.find("copreempt();").expect("handler must copreempt");
    assert!(gate < swap, "the PC gate must precede the copreempt() call");
}

/// I#885 tripwire. Under Boehm a stopped thread is scanned as
/// `[sp, stack_end)`. `switch_to_g` used to publish the coroutine's stack top
/// as `stack_end` (`set_bottom(m, &g->sb)`) BEFORE the swap that moves `sp`
/// there, and restore the native bottom only AFTER swapping back, so a
/// stop-the-world in either gap saw `sp` and `stack_end` on different stacks:
/// a multi-MB cross-mapping range, and a mark thread faulted in an unmapped
/// hole. The fix never changes `stack_end` after the thread is registered
/// (it stays the native stack top) and instead corrects the recorded `sp` at
/// scan time (`GC_set_sp_corrector`), when the world is stopped and `sp` /
/// `stack_end` cannot be torn. So the switch path must not move the bottom.
#[test]
fn switch_to_g_does_not_move_the_boehm_stack_bottom() {
    let src = RUNTIME_C;
    let start = src
        .find("static void switch_to_g(M *m, G *g) {")
        .expect("switch_to_g must exist in zaprt.c");
    let body = strip_c_comments(
        &src[start..start + src[start..].find("\n}\n").expect("switch_to_g must end")],
    );
    for forbidden in ["set_bottom(", "GC_set_stackbottom("] {
        assert!(
            !body.contains(forbidden),
            "I#885: switch_to_g must not call `{forbidden}`: moving Boehm's stack bottom \
             around the context switch leaves a window where a stop-the-world sees sp on \
             one stack and the bottom on the other. Keep the bottom fixed at the native \
             stack top and fix up sp in the GC_set_sp_corrector hook instead."
        );
    }
}

/// The companion half of I#885: with the per-switch bottom updates gone, the
/// scheduler must install the `GC_set_sp_corrector` hook (Boehm builds) that
/// maps a thread captured while running on a coroutine's stack to an empty
/// native range; the coroutine's stack is still scanned as heap through its `G`.
#[test]
fn scheduler_installs_the_boehm_sp_corrector() {
    let code = strip_c_comments(RUNTIME_C);
    assert!(
        code.contains("GC_set_sp_corrector(zap_sp_corrector)"),
        "I#885: the scheduler must install `GC_set_sp_corrector(zap_sp_corrector)` \
         (non-Immix builds) so a thread stopped while running on a green stack is not \
         scanned as a cross-stack range"
    );
}

/// The companion half of the I#869 contract: `switch_to_g` is the ONLY way a
/// coroutine is entered or re-entered, so it must record the resuming M in the
/// G before it swaps the coroutine in (otherwise `g_bootstrap` would read a
/// stale or NULL `run_m`).
#[test]
fn switch_to_g_records_the_resuming_m_before_swapping_in() {
    let src = RUNTIME_C;
    let start = src
        .find("static void switch_to_g(M *m, G *g) {")
        .expect("switch_to_g must exist in zaprt.c");
    let body = &src[start..start + src[start..].find("\n}\n").expect("switch_to_g must end")];
    let set = body
        .find("g->run_m = m;")
        .expect("I#869: switch_to_g must record `g->run_m = m` for g_bootstrap");
    let swap = body
        .find("zap_ctx_swap(&m->sched_ctx, &g->ctx)")
        .expect("switch_to_g must swap the coroutine in");
    assert!(
        set < swap,
        "I#869: `g->run_m = m` must happen BEFORE the coroutine is swapped in"
    );
}

/// Text of the runtime fragment at manifest path `runtime/<name>`.
fn fragment_text(path: &str) -> &'static str {
    runtime_manifest::RUNTIME_FRAGMENTS
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no RUNTIME_FRAGMENTS row for {path}"))
        .text
}

/// Body (comments stripped) of the C function defined in runtime fragment
/// `runtime/<frag>` whose definition starts with `sig`.
fn frag_fn_body(frag: &str, sig: &str) -> String {
    let src = fragment_text(frag);
    let start = src
        .find(sig)
        .unwrap_or_else(|| panic!("{frag} must define `{sig}`"));
    let end = start + src[start..].find("\n}\n").expect("function must end");
    strip_c_comments(&src[start..end])
}

/// Body (comments stripped) of the C function in `runtime/crypto.inc.c` whose
/// definition starts with `sig`. (#1600 source-contract helper; named distinctly
/// so it never collides with other fragment helpers.)
fn crypto_fn_body(sig: &str) -> String {
    frag_fn_body("runtime/crypto.inc.c", sig)
}

/// #1599 tripwire. `zap_strbuf_ensure` (shared by `str.expandtabs` /
/// `str.translate` / `str.format_map`) grows a scratch buffer with `realloc`.
/// The leaky form assigned `realloc`'s result straight back into `buf` before
/// the `NULL` check — on a growth failure libc keeps the OLD allocation live,
/// but the helper has overwritten its only pointer with `NULL` and then raises
/// `MemoryError`, so a caught-and-retried caller leaks one buffer per failure.
/// The fix captures `realloc` into a temporary and `free(buf)`s the old pointer
/// before raising. This pins the source-level contract on every host (the leak
/// itself is not reproducible without injected allocation faults).
#[test]
fn strbuf_ensure_frees_old_buffer_before_raising_1599() {
    let body = frag_fn_body("runtime/str.inc.c", "static char *zap_strbuf_ensure(");
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();

    // The leaky pattern — assigning realloc's result directly into `buf` before
    // the NULL check — must be gone (either cast or uncast form).
    assert!(
        !compact.contains("buf=realloc(buf") && !compact.contains("buf=(char*)realloc(buf"),
        "#1599: zap_strbuf_ensure must not assign realloc() straight back into \
         `buf` (that leaks the old buffer on a growth failure); capture it in a \
         temporary and only assign on success:\n{body}"
    );

    // The old buffer must be released on the failure path, before the raise.
    let free_pos = compact.find("free(buf)").unwrap_or_else(|| {
        panic!(
            "#1599: zap_strbuf_ensure must free the old buffer on a realloc \
             failure before raising MemoryError:\n{body}"
        )
    });
    let raise_pos = compact
        .find("zap_panic_typed(ZAP_EXC_MEMORY_ERROR")
        .expect("#1599: zap_strbuf_ensure raises MemoryError on allocation failure");
    assert!(
        free_pos < raise_pos,
        "#1599: the old buffer must be freed BEFORE MemoryError is raised \
         (the raise unwinds past the helper, so a later free never runs):\n{body}"
    );
}

/// #1600 tripwire (allocation failure). `crypto.token_urlsafe(nbytes)` mallocs a
/// scratch buffer sized by the caller. A failed scratch allocation used to raise
/// `ValueError`; per the #1581 temp-allocation policy it must raise a catchable
/// `MemoryError`. A negative `nbytes` is still a `ValueError` (bad caller input).
#[test]
fn token_urlsafe_alloc_failure_is_memoryerror_1600() {
    let body = crypto_fn_body("void *zap_crypto_token_urlsafe(");
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();

    // A negative length is bad caller input -> ValueError (unchanged).
    assert!(
        compact.contains("if(nbytes<0){zap_panic_typed(ZAP_EXC_VALUE_ERROR"),
        "#1600: a negative nbytes must still raise ValueError:\n{body}"
    );
    // A scratch-allocation failure -> MemoryError, not ValueError.
    assert!(
        compact.contains("if(!rnd){zap_panic_typed(ZAP_EXC_MEMORY_ERROR"),
        "#1600: a failed scratch malloc must raise MemoryError:\n{body}"
    );
    assert!(
        !compact.contains("if(!rnd){zap_panic_typed(ZAP_EXC_VALUE_ERROR"),
        "#1600: the scratch-allocation failure must no longer raise ValueError:\n{body}"
    );
}

/// #1600 tripwire (entropy failure / scratch leak). `token_urlsafe` must fill its
/// scratch through the NON-raising CSPRNG helper and `free()` the scratch before
/// an entropy failure raises `OSError` — otherwise the unwind bypasses the free
/// and a caught-and-retried caller leaks one buffer per failure. It must not call
/// the raising `zap_crypto_fill_random` directly (that unwind would skip the free).
#[test]
fn token_urlsafe_frees_scratch_before_entropy_oserror_1600() {
    let body = crypto_fn_body("void *zap_crypto_token_urlsafe(");
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();

    // Fills via the non-raising helper, never the raising one.
    assert!(
        compact.contains("zap_crypto_fill_random_try(rnd"),
        "#1600: token_urlsafe must fill via the non-raising zap_crypto_fill_random_try \
         so it can free its scratch on failure:\n{body}"
    );
    assert!(
        !compact.contains("zap_crypto_fill_random(rnd"),
        "#1600: token_urlsafe must not call the raising zap_crypto_fill_random directly \
         (its unwind would skip the free(rnd)):\n{body}"
    );
    // The scratch is released before the OSError raise.
    let os_pos = compact
        .find("zap_panic_typed(ZAP_EXC_OS_ERROR")
        .expect("#1600: token_urlsafe must raise OSError on an entropy failure");
    assert!(
        compact[..os_pos].contains("free(rnd)"),
        "#1600: the scratch buffer must be freed BEFORE OSError is raised:\n{body}"
    );
}

/// #1600 companion: the CSPRNG fill is split into a non-raising core
/// (`zap_crypto_fill_random_try`, returning an error message or NULL) and a thin
/// raising wrapper (`zap_crypto_fill_random`) that keeps the `OSError` contract
/// for its GC-/stack-backed callers (random_bytes / token_hex / randbelow /
/// uuid). The core still closes the `/dev/urandom` descriptor on a read failure
/// before returning the message.
#[test]
fn csprng_fill_split_into_nonraising_core_and_raising_wrapper_1600() {
    // The non-raising core returns a message (const char *) and never panics.
    let core = crypto_fn_body("static const char *zap_crypto_fill_random_try(");
    assert!(
        !core.contains("zap_panic_typed("),
        "#1600: the non-raising CSPRNG core must not raise; it returns an error message:\n{core}"
    );
    let core_compact: String = core.chars().filter(|c| !c.is_whitespace()).collect();
    // The fallback descriptor is still closed on a read failure before returning.
    assert!(
        core_compact.contains("close(fd);return"),
        "#1600: the CSPRNG core must close the /dev/urandom fd on a read failure \
         before returning the error message:\n{core}"
    );

    // The thin wrapper raises OSError from the core's message, preserving the
    // catchable-OSError contract (#1580) for the GC-/stack-backed callers.
    let wrapper = crypto_fn_body("static void zap_crypto_fill_random(");
    let wrap_compact: String = wrapper.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        wrap_compact.contains("zap_crypto_fill_random_try(")
            && wrap_compact.contains("zap_panic_typed(ZAP_EXC_OS_ERROR"),
        "#1600: zap_crypto_fill_random must delegate to the core and raise OSError on failure:\n{wrapper}"
    );
}

#[test]
fn decimal_engine_compiles_and_checks_native_results() {
    use std::process::Command;

    let dir = std::env::temp_dir().join(format!("zap-decimal-engine-test-{}", std::process::id()));
    runtime_manifest::write_tu_fragments(&dir).expect("write the Decimal runtime inputs");
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/zapdecimal_test.c");
    let bin = dir.join(if cfg!(windows) {
        "decimal.exe"
    } else {
        "decimal"
    });
    let compiler = std::env::var("ZAP_CC").unwrap_or_else(|_| "cc".to_string());
    let build = Command::new(compiler)
        .args(["-std=c11", "-O1", "-I"])
        .arg(&dir)
        .arg(src)
        .arg("-lm")
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("run the C compiler");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let result = Command::new(bin)
        .output()
        .expect("run the Decimal bridge tests");
    let _ = std::fs::remove_dir_all(dir);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
