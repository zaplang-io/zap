//! Shared end-to-end test harness for the `.zap` corpora.
//!
//! The golden ([`golden.rs`]), conformance ([`conformance.rs`]) and
//! CPython-differential ([`diff_cpython.rs`]) integration tests all compile
//! `.zap` programs through `zapc` → LLVM → clang → link → execute, one program
//! per fixture. That work is embarrassingly parallel and dominates the wall-clock
//! of every heavy CI leg, so this module owns the one place all three corpora use
//! to run it: a bounded worker pool with a timeout guard, the compile/run split,
//! and the width-selection policy.
//!
//! ## Two-pass width policy (zaplang-io/zap#1305)
//!
//! The pool runs each corpus in **two passes**:
//!
//! * a **wide** pass for ordinary fixtures, at `ZAP_GOLDEN_JOBS` workers
//!   (default **2**); and
//! * a **conservative** pass for the sensitivity-classified subset, at
//!   `ZAP_GOLDEN_SENSITIVE_JOBS` workers (default `min(2, wide)`, and never more
//!   than the wide width).
//!
//! The wide default stays at 2 so a local `cargo test` never suddenly saturates a
//! contributor's machine; CI drives the widening by exporting
//! `ZAP_GOLDEN_JOBS=$(nproc)` on the heavy legs. Because the two passes run back
//! to back (ordinary drains before sensitive starts), peak concurrency is bounded
//! by the wide width.
//!
//! A fixture is **sensitive** ([`is_sensitive`]) when it is one of the
//! concurrency / GC / scheduler timing-sensitive programs with a flake history
//! under load (the `#223` GC-deadlock family, the boehm-flaky `#295`, the
//! quarantined aarch64 stress goldens) OR when it still runs under a single
//! compile+link+run deadline where linker starvation on a loaded runner could be
//! misreported as a hang (`#1113`) — namely the whole `tests/race/*` corpus. See
//! [`is_sensitive_name`] for the exact rule.
//!
//! Local/non-CI callers are unaffected by default: with no env set, both passes
//! run at width 2, exactly as before.
//!
//! ## Corpus sharding (zaplang-io/zap#2564)
//!
//! `ZAP_GOLDEN_SHARDS=N` + `ZAP_GOLDEN_SHARD=k` make [`run_e2e_parallel`] run
//! only fixture `i % N == k` of each (sorted) corpus, and `ZAP_GOLDEN_SHARD=none`
//! runs none. The merge queue uses this to run each corpus exactly once per
//! collector across parallel runners. See [`ShardSpec`]. With neither variable
//! set, every fixture runs.

#![allow(dead_code)]

use std::path::Path;
// Only the codegen-gated pool functions below handle owned paths; gate the
// import so the host (no-LLVM) build doesn't warn it unused under `-D warnings`.
#[cfg(feature = "codegen")]
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Width selection — pure, host-testable (no `codegen` feature needed).
// ---------------------------------------------------------------------------

/// Parse a worker-count env value: a trimmed, positive integer, else `default`.
/// A missing / blank / non-numeric / zero value falls back to `default`, so a
/// typo never silently serializes (or over-widens) the suite.
pub fn parse_jobs(value: Option<&str>, default: usize) -> usize {
    value
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&n| n >= 1)
        .unwrap_or(default)
}

/// Wide pool width for ordinary fixtures: `ZAP_GOLDEN_JOBS`, default **2**.
/// `ZAP_GOLDEN_JOBS=1` restores fully serial execution; CI sets it to the runner
/// core count (`$(nproc)`).
pub fn golden_jobs() -> usize {
    parse_jobs(std::env::var("ZAP_GOLDEN_JOBS").ok().as_deref(), 2)
}

/// Conservative pool width for the sensitive subset: `ZAP_GOLDEN_SENSITIVE_JOBS`,
/// default `min(2, golden_jobs())`. Clamped to never exceed the wide width, so
/// `ZAP_GOLDEN_JOBS=1` (serial) also serializes the sensitive pass.
pub fn sensitive_jobs() -> usize {
    let wide = golden_jobs();
    let default = wide.min(2);
    parse_jobs(
        std::env::var("ZAP_GOLDEN_SENSITIVE_JOBS").ok().as_deref(),
        default,
    )
    .min(wide)
}

// ---------------------------------------------------------------------------
// Corpus sharding (zaplang-io/zap#2564) — pure, host-testable.
// ---------------------------------------------------------------------------

/// Which slice of an end-to-end corpus this process runs.
///
/// CI splits each heavy collector leg into a `unit` part (every non-corpus test,
/// corpus skipped) and N `corpus-k` parts that each run one deterministic slice
/// of every corpus, so the corpus runs exactly once per collector, spread across
/// parallel runners. Selection is by position in the **sorted** fixture list:
/// fixture `i` belongs to shard `i % N`. That is a partition of the list by
/// construction: no fixture is in two shards and none is left out, for any `N`.
/// Shard sizes differ by at most one.
///
/// Configured by two env vars, both read by [`shard_spec`]:
///
/// * `ZAP_GOLDEN_SHARDS=N`: the number of shards (a positive integer).
/// * `ZAP_GOLDEN_SHARD=k`: this process's shard, `0 <= k < N`; or the literal
///   `none` to skip every corpus fixture (the CI `unit` part, whose corpus runs
///   on the `corpus-k` parts instead).
///
/// With neither set, every fixture runs: the local default is unchanged. A
/// malformed or inconsistent configuration is a hard error (see
/// [`parse_shard_spec`]); a typo must never silently drop part of a corpus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShardSpec {
    /// Run every fixture (no sharding: the local default).
    All,
    /// Run no corpus fixture (`ZAP_GOLDEN_SHARD=none`).
    Skip,
    /// Run fixture `i` iff `i % count == index`.
    Slice { index: usize, count: usize },
}

/// A trimmed env value, with blank treated as unset.
fn norm_env(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}

/// Parse the shard configuration from the raw `ZAP_GOLDEN_SHARD` (`shard`) and
/// `ZAP_GOLDEN_SHARDS` (`shards`) values. Blank counts as unset.
///
/// | `shard`        | `shards`     | result                                  |
/// |----------------|--------------|-----------------------------------------|
/// | unset          | unset        | `All`                                   |
/// | `none`         | any / unset  | `Skip`                                  |
/// | `k`            | `N`, `k < N` | `Slice { index: k, count: N }` (`N = 1` is `All`) |
/// | `k`            | unset        | error: half a configuration             |
/// | unset          | `N`          | error: half a configuration             |
/// | `k >= N`, `N = 0`, non-numeric | | error                                |
pub fn parse_shard_spec(shard: Option<&str>, shards: Option<&str>) -> Result<ShardSpec, String> {
    let (shard, shards) = (norm_env(shard), norm_env(shards));
    if shard.is_some_and(|s| s.eq_ignore_ascii_case("none")) {
        return Ok(ShardSpec::Skip);
    }
    match (shard, shards) {
        (None, None) => Ok(ShardSpec::All),
        (Some(k), None) => Err(format!(
            "ZAP_GOLDEN_SHARD={k} is set but ZAP_GOLDEN_SHARDS is not; set both (or neither)"
        )),
        (None, Some(n)) => Err(format!(
            "ZAP_GOLDEN_SHARDS={n} is set but ZAP_GOLDEN_SHARD is not; set both (or neither)"
        )),
        (Some(k), Some(n)) => {
            let count: usize = n
                .parse()
                .map_err(|_| format!("ZAP_GOLDEN_SHARDS={n:?} is not a non-negative integer"))?;
            if count == 0 {
                return Err("ZAP_GOLDEN_SHARDS must be at least 1".to_string());
            }
            let index: usize = k.parse().map_err(|_| {
                format!("ZAP_GOLDEN_SHARD={k:?} is not a non-negative integer or `none`")
            })?;
            if index >= count {
                return Err(format!(
                    "ZAP_GOLDEN_SHARD={index} is out of range for ZAP_GOLDEN_SHARDS={count} \
                     (valid: 0..={})",
                    count - 1
                ));
            }
            if count == 1 {
                Ok(ShardSpec::All)
            } else {
                Ok(ShardSpec::Slice { index, count })
            }
        }
    }
}

/// The shard configuration from the environment. Panics, failing the test
/// loudly, on a malformed configuration, so a CI typo can't silently skip
/// fixtures.
pub fn shard_spec() -> ShardSpec {
    let shard = std::env::var("ZAP_GOLDEN_SHARD").ok();
    let shards = std::env::var("ZAP_GOLDEN_SHARDS").ok();
    parse_shard_spec(shard.as_deref(), shards.as_deref())
        .unwrap_or_else(|e| panic!("invalid corpus shard configuration: {e}"))
}

/// Keep only this shard's fixtures. The list is sorted (and de-duplicated)
/// first, so the split never depends on the caller's order or on directory
/// iteration order. Every process sees the same list and makes the same split.
pub fn select_shard<T: Ord>(mut items: Vec<T>, spec: ShardSpec) -> Vec<T> {
    items.sort();
    items.dedup();
    match spec {
        ShardSpec::All => items,
        ShardSpec::Skip => Vec::new(),
        ShardSpec::Slice { index, count } => items
            .into_iter()
            .enumerate()
            .filter(|(i, _)| i % count == index)
            .map(|(_, p)| p)
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Sensitivity classification.
// ---------------------------------------------------------------------------

/// Classify a fixture path string as sensitive (must run in the conservative
/// lane) by name alone — the pure, host-testable core of [`is_sensitive`].
///
/// Several independent signals, any of which qualifies:
///
/// * the fixture lives under `tests/race/` — that corpus still runs a single
///   `zap run` (compile+link+run) under one deadline, so at a wide width a
///   linker starved of CPU could be misreported as a program hang (`#1113`);
///   its programs are also concurrency-heavy; and
/// * the fixture name contains `stress` or `preempt` — the scheduler / GC /
///   concurrency stress + preemption programs that are timing-sensitive under
///   load and have a flake history (`#223` family, `#295`); and
/// * the fixture name contains `timeout`, `deadline`, or `cancel` — the
///   scope-deadline / cancellation / spawn-timeout programs assert on a *wall-
///   clock* deadline enforced by the scheduler, so at the wide `$(nproc)` width
///   CPU starvation makes the program itself miss its deadline and trip the 60s
///   `[run]` ceiling (observed after the `#1305` widening: the `scope_timeout*`
///   and `spawn_forms_timeout` conformance fixtures, and the net/TLS
///   `*_deadline` / `*_timeout` / `*_cancel` goldens). These are genuinely
///   timing-sensitive at *run* time, independent of the `#1113` build issue.
///
/// A sensitive fixture whose name matches none of these still has the explicit
/// `<fixture>.serial` sidecar escape hatch (see [`is_sensitive`]) — used, e.g.,
/// for `scope_cleanup`, which is scheduler-sensitive but carries no marker word.
///
/// Erring toward classifying a borderline fixture as sensitive only costs it the
/// wide lane's extra parallelism; it never risks correctness, so the rule is
/// deliberately conservative. (`scope`/`scoped` is deliberately NOT a marker: it
/// would pull in deterministic `scoped_*` drop-glue/`with` fixtures that are not
/// timing-sensitive.)
pub fn is_sensitive_name(path: &str) -> bool {
    let in_race_corpus = path.contains("/race/") || path.contains("\\race\\");
    let stress_or_preempt = path.contains("stress") || path.contains("preempt");
    // Wall-clock-deadline / cancellation programs: the scheduler enforces the
    // deadline, so core starvation at the wide width makes them miss it (#1305).
    let timing = path.contains("timeout") || path.contains("deadline") || path.contains("cancel");
    in_race_corpus || stress_or_preempt || timing
}

/// Whether a fixture must run in the conservative (low-width) lane. Combines the
/// name-based rule ([`is_sensitive_name`]) with an explicit `<fixture>.serial`
/// sidecar escape hatch — the same sidecar convention as `.skip_arch`/`.env` —
/// so a timing-sensitive fixture whose name doesn't match can still be pinned to
/// the conservative lane without code changes.
pub fn is_sensitive(path: &Path) -> bool {
    if is_sensitive_name(&path.to_string_lossy()) {
        return true;
    }
    path.with_extension("serial").exists()
}

/// The RUN-phase timeout for a fixture. Defaults to `default` (the tight 60s
/// ceiling that catches a true program hang without masking a `cc`/`ld` slowdown,
/// zaplang-io/zap#1113), but an optional `<fixture>.run_timeout` sidecar — one
/// integer number of seconds — raises it for a fixture whose *program* is
/// legitimately slow or timing-fragile even in the conservative lane. The lane
/// width (`is_sensitive` / `.serial`) reduces CPU contention; this sidecar is the
/// orthogonal lever for a fixture whose own wall-clock timeouts sit near the
/// default ceiling (e.g. `tls_sensitive`, whose per-read timeout is 120s, so a
/// starved-but-correct run can exceed 60s). A missing / malformed sidecar, or a
/// value below the default, keeps the default — the sidecar only ever raises it.
pub fn run_timeout_for(path: &Path, default: std::time::Duration) -> std::time::Duration {
    // The first non-blank, non-comment (`#`) line that parses as an integer
    // number of seconds — the same comment-tolerant convention as `.skip_arch`.
    let secs = std::fs::read_to_string(path.with_extension("run_timeout"))
        .ok()
        .and_then(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .find_map(|l| l.parse::<u64>().ok())
        });
    match secs {
        Some(s) if std::time::Duration::from_secs(s) > default => std::time::Duration::from_secs(s),
        _ => default,
    }
}

// ---------------------------------------------------------------------------
// Per-fixture outcome.
// ---------------------------------------------------------------------------

/// Outcome of running a single fixture. `Skipped` covers an architecture-
/// quarantined fixture (see golden.rs's `skipped_on_this_arch`); `Failed`
/// carries the human-readable mismatch/exit/stderr message to surface.
pub enum Outcome {
    Pass,
    Skipped,
    Failed(String),
}

// ---------------------------------------------------------------------------
// Process execution with a hang guard + the compile/run deadline split.
// (Codegen-only: these spawn `zapc` and the compiled program.)
// ---------------------------------------------------------------------------

/// Run `cmd`, capturing stdout/stderr, but FAIL FAST if it does not finish
/// within `timeout` — a hung fixture (e.g. a wait on a signal/channel that never
/// fires) then fails deterministically instead of stalling the whole CI run until
/// the job's global timeout. stdout/stderr are drained on threads so the child
/// never blocks on a full pipe buffer.
#[cfg(feature = "codegen")]
pub fn run_with_timeout(
    mut cmd: std::process::Command,
    timeout: std::time::Duration,
    label: &str,
) -> std::process::Output {
    use std::io::Read;
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn zapc");
    let mut out = child.stdout.take().expect("stdout pipe");
    let mut err = child.stderr.take().expect("stderr pipe");
    let out_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.read_to_end(&mut b);
        b
    });
    let err_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err.read_to_end(&mut b);
        b
    });
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait().expect("try_wait") {
            Some(s) => break s,
            None => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!(
                        "{label} did not finish within {timeout:?} — timed out and \
                         was killed. A `[run]` timeout means the compiled program hung \
                         (deadlock/livelock); a `[build]` timeout means the compiler/linker \
                         stalled — usually CPU starvation on an overloaded runner, not a \
                         program bug (see zaplang-io/zap#1113)."
                    );
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    };
    let stdout = out_t.join().unwrap_or_default();
    let stderr = err_t.join().unwrap_or_default();
    std::process::Output {
        status,
        stdout,
        stderr,
    }
}

/// A unique, per-invocation output path for a fixture's compiled binary, so the
/// parallel pool never collides on `-o`. Derived from the fixture stem, this
/// process id, and a monotonic counter.
#[cfg(feature = "codegen")]
fn unique_out_path(source: &std::path::Path) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CTR: AtomicUsize = AtomicUsize::new(0);
    let n = CTR.fetch_add(1, Ordering::Relaxed);
    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("fixture");
    std::env::temp_dir().join(format!("zap-golden-{stem}-{}-{n}", std::process::id()))
}

/// Compile a fixture with `zapc build -o <tmp>` under a GENEROUS ceiling, then
/// run the produced binary under the TIGHT `run_timeout`. This is the whole
/// point of the split (zaplang-io/zap#1113): the tight per-fixture deadline must
/// cover only the compiled program's execution, never `cc`/`ld` — otherwise a
/// linker starved of CPU on an overloaded runner trips the deadline and is
/// misreported as a "hang in the compiled program". The build still has its own
/// (large) ceiling so a genuine compiler/linker *deadlock* still fails, just not
/// on mere slowness. `envs` are applied to BOTH phases: some are build-time
/// (e.g. `ZAP_ZENV` for project dependency resolution), others run-time (e.g.
/// scheduler knobs like `MAXPROCS`).
///
/// Returns `(status, stdout, stderr)` matching what `zapc run` used to produce:
/// on a build failure, the build's own output (so a compile-diagnostic fixture
/// still works); on success, the run's exit status and stdout, with build and
/// run stderr concatenated (so a compile *warning* a fixture asserts on is still
/// present).
#[cfg(feature = "codegen")]
pub fn compile_then_run(
    bin: &str,
    source: &std::path::Path,
    envs: &[(String, String)],
    run_timeout: std::time::Duration,
) -> (std::process::ExitStatus, Vec<u8>, Vec<u8>) {
    use std::process::Command;
    // Large enough that normal compile+link, even on a saturated runner, never
    // reaches it, but a true compiler/linker deadlock still fails deterministically.
    let build_ceiling = std::time::Duration::from_secs(300);
    let out = unique_out_path(source);

    let mut build = Command::new(bin);
    build.arg("build").arg(source).arg("-o").arg(&out);
    for (k, v) in envs {
        build.env(k, v);
    }
    let build_out = run_with_timeout(
        build,
        build_ceiling,
        &format!("{} [build]", source.display()),
    );
    if !build_out.status.success() {
        // Compile/link failed (or a diagnostic fixture that expects a nonzero
        // exit): surface the build output verbatim, exactly as `zapc run` would
        // have on a compile failure.
        return (build_out.status, build_out.stdout, build_out.stderr);
    }

    let mut run = Command::new(&out);
    for (k, v) in envs {
        run.env(k, v);
    }
    let run_out = run_with_timeout(run, run_timeout, &format!("{} [run]", source.display()));
    let _ = std::fs::remove_file(&out);

    let mut stderr = build_out.stderr;
    stderr.extend_from_slice(&run_out.stderr);
    (run_out.status, run_out.stdout, stderr)
}

/// Parse an optional `KEY=VALUE` env sidecar into pairs, skipping blanks and
/// `#` comments. `$PROJDIR` in a value is replaced with `projdir` when given
/// (used by project fixtures to point `ZAP_ZENV` at a prebuilt `zenv/`).
#[cfg(feature = "codegen")]
pub fn parse_env_sidecar(path: &std::path::Path, projdir: Option<&str>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Ok(contents) = std::fs::read_to_string(path) {
        for line in contents.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let v = match projdir {
                    Some(p) => v.trim().replace("$PROJDIR", p),
                    None => v.trim().to_string(),
                };
                out.push((k.trim().to_string(), v));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The two-pass bounded worker pool.
// ---------------------------------------------------------------------------

/// Run `work` over `items` on a bounded pool of `jobs` worker threads. Workers
/// pull fixtures off a shared index so the pool stays bounded (no
/// thread-per-fixture fan-out). Outcomes are collected and, after the pool
/// drains, failures are returned in the original (sorted) `items` order, so a
/// failure prints identically regardless of scheduling and concurrent fixtures
/// never interleave into unreadable output. A hang still panics loudly from
/// inside [`run_with_timeout`], failing the test fast rather than being silenced.
#[cfg(feature = "codegen")]
fn run_pool<F>(items: &[PathBuf], jobs: usize, work: &F) -> Vec<String>
where
    F: Fn(&std::path::Path) -> Outcome + Sync,
{
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    if items.is_empty() {
        return Vec::new();
    }
    let jobs = jobs.min(items.len()).max(1);
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, Outcome)>> = Mutex::new(Vec::with_capacity(items.len()));

    std::thread::scope(|scope| {
        for _ in 0..jobs {
            let next = &next;
            let results = &results;
            scope.spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() {
                    break;
                }
                let outcome = work(&items[i]);
                results.lock().expect("results lock").push((i, outcome));
            });
        }
    });

    let mut results = results.into_inner().expect("results lock");
    results.sort_by_key(|(i, _)| *i);

    let mut failures = Vec::new();
    for (i, outcome) in results {
        if let Outcome::Failed(msg) = outcome {
            failures.push(format!("{}:\n{msg}", items[i].display()));
        }
    }
    failures
}

/// Run an end-to-end corpus in two passes (zaplang-io/zap#1305): a **wide** pass
/// ([`golden_jobs`]) over the ordinary fixtures and a **conservative** pass
/// ([`sensitive_jobs`]) over the sensitivity-classified subset ([`is_sensitive`]),
/// then assert the aggregated outcome. The passes run back to back so peak
/// concurrency never exceeds the wide width.
///
/// An optional `ZAP_GOLDEN_ONLY` allowlist (comma-separated path substrings)
/// filters the corpus first — CI's "Test under LTO" step sets it to a small,
/// representative slice so the LTO build is exercised end-to-end without
/// re-linking the entire corpus under `-O2 -flto`. Patterns that match nothing
/// contribute nothing; this runner is shared across the golden / project / race /
/// conformance / diff corpora, so an allowlist of golden stems is expected to
/// filter the other corpora to zero.
///
/// `ZAP_GOLDEN_SHARD` / `ZAP_GOLDEN_SHARDS` then keep one deterministic slice of
/// what is left (see [`ShardSpec`]); CI uses this to spread each corpus over
/// parallel runners, and `ZAP_GOLDEN_SHARD=none` skips the corpus entirely on
/// the leg that runs every other test.
///
/// Failures from both passes are merged and sorted by fixture path, so the report
/// is deterministic and readable regardless of scheduling or which lane a fixture
/// ran in.
#[cfg(feature = "codegen")]
pub fn run_e2e_parallel<F>(items: Vec<PathBuf>, work: F)
where
    F: Fn(&std::path::Path) -> Outcome + Sync,
{
    let items: Vec<PathBuf> = match std::env::var("ZAP_GOLDEN_ONLY") {
        Ok(list) if !list.trim().is_empty() => {
            let pats: Vec<String> = list
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            items
                .into_iter()
                .filter(|p| {
                    let s = p.to_string_lossy();
                    pats.iter().any(|pat| s.contains(pat.as_str()))
                })
                .collect()
        }
        _ => items,
    };

    // Then keep only this process's shard (zaplang-io/zap#2564). Unset
    // `ZAP_GOLDEN_SHARD`/`ZAP_GOLDEN_SHARDS` = every fixture, as before.
    let spec = shard_spec();
    let total = items.len();
    let items = select_shard(items, spec);
    if spec != ShardSpec::All {
        eprintln!(
            "corpus shard {spec:?}: running {} of {total} fixture(s)",
            items.len()
        );
    }

    if items.is_empty() {
        return;
    }

    // Partition into the conservative (sensitive) and wide (ordinary) lanes. The
    // input is already sorted, and `partition` preserves relative order, so each
    // lane stays sorted.
    let (sensitive, ordinary): (Vec<PathBuf>, Vec<PathBuf>) =
        items.into_iter().partition(|p| is_sensitive(p));

    let mut failures = run_pool(&ordinary, golden_jobs(), &work);
    failures.extend(run_pool(&sensitive, sensitive_jobs(), &work));
    // Both lanes are individually sorted; sort the merged failures by their
    // leading path so the report order is deterministic across lanes.
    failures.sort();

    assert!(
        failures.is_empty(),
        "{} end-to-end fixture(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

// ---------------------------------------------------------------------------
// Host-side unit tests for the pure width/classification policy (no LLVM).
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_jobs_rules() {
        assert_eq!(parse_jobs(None, 2), 2, "missing -> default");
        assert_eq!(parse_jobs(Some(""), 2), 2, "blank -> default");
        assert_eq!(parse_jobs(Some("   "), 2), 2, "whitespace -> default");
        assert_eq!(
            parse_jobs(Some("0"), 2),
            2,
            "zero -> default (never serialize to 0)"
        );
        assert_eq!(parse_jobs(Some("nope"), 2), 2, "garbage -> default");
        assert_eq!(parse_jobs(Some("1"), 2), 1, "explicit serial honored");
        assert_eq!(parse_jobs(Some("  16 "), 2), 16, "trimmed integer honored");
        assert_eq!(parse_jobs(None, 8), 8, "default is configurable");
    }

    #[test]
    fn sensitive_names_classified() {
        // Stress / preemption fixtures (flake history under load).
        for s in [
            "tests/golden/gc_stress.zap",
            "tests/golden/concurrent_queue_mpsc_coro_stress.zap",
            "tests/golden/immix_evac_coro_stress.zap",
            "tests/golden/scheduler_stress.zap",
            "tests/golden/coroutine_preempt_window_stress.zap",
            "tests/golden/preemption.zap",
            "tests/golden/gc_collect_preempt_stress.zap",
        ] {
            assert!(is_sensitive_name(s), "{s} should be sensitive");
        }
        // The whole race corpus (single-deadline `zap run`, #1113 exposure).
        for s in [
            "tests/race/racy_counter.zap",
            "tests/race/clean_mutex.zap",
            "tests/race/clean_heap_evac.zap",
        ] {
            assert!(
                is_sensitive_name(s),
                "{s} (race corpus) should be sensitive"
            );
        }
        // Wall-clock-deadline / cancellation programs (zaplang-io/zap#1305): the
        // scheduler enforces the deadline, so they starve + miss it at the wide
        // width. Regression source: these starved after the pool widened.
        for s in [
            "tests/conformance/scope_timeout.zap",
            "tests/conformance/scope_timeout_sever.zap",
            "tests/conformance/spawn_forms_timeout.zap",
            "tests/golden/net_connect_deadline.zap",
            "tests/golden/tls_scope_read_cancel.zap",
            "tests/golden/http_client_timeout.zap",
            "tests/golden/process_check_timeout.zap",
        ] {
            assert!(
                is_sensitive_name(s),
                "{s} (timing/deadline) should be sensitive"
            );
        }
    }

    #[test]
    fn ordinary_names_not_classified() {
        // Ordinary functional fixtures — including ones that touch concurrency
        // primitives but are fast, deterministic and not load-sensitive — stay in
        // the wide lane so the suite actually speeds up.
        for s in [
            "tests/golden/hello.zap",
            "tests/golden/fib.zap",
            "tests/golden/dict_word_count.zap",
            "tests/golden/channel_float.zap",
            "tests/golden/atomic_basics.zap",
            "tests/golden/threading_basic.zap",
            "tests/golden/select_stmt.zap",
            "tests/golden/coroutines.zap",
            "tests/conformance/truthiness.zap",
            "tests/diff/arithmetic.zap",
            // `scope`/`scoped` is intentionally NOT a marker: these are
            // deterministic structured-concurrency / drop-glue / `with` fixtures,
            // not wall-clock-deadline tests, so they must stay in the wide lane.
            "tests/golden/scope_join.zap",
            "tests/golden/scope_group.zap",
            "tests/golden/scoped_with_basic.zap",
            "tests/golden/scoped_field_drop_glue.zap",
        ] {
            assert!(!is_sensitive_name(s), "{s} should NOT be sensitive");
        }
    }

    #[test]
    fn serial_sidecar_routes_scope_cleanup_to_conservative_lane() {
        // scope_cleanup carries no marker word, so is_sensitive_name is false …
        assert!(
            !is_sensitive_name("tests/conformance/scope_cleanup.zap"),
            "scope_cleanup should not match a name marker (it uses the sidecar)"
        );
        // … but the committed `scope_cleanup.serial` sidecar must pin it sensitive
        // through the full is_sensitive() path (the #1305 regression fix).
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("crates/driver has a two-level parent")
            .join("tests/conformance/scope_cleanup.zap");
        assert!(
            is_sensitive(&fixture),
            "scope_cleanup.serial sidecar must route {} to the conservative lane",
            fixture.display()
        );
    }

    // -- Corpus sharding (zaplang-io/zap#2564) --------------------------------

    fn repo_root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("crates/driver has a two-level parent")
            .to_path_buf()
    }

    /// Assert `shards` is an exact partition of `all`: every item in exactly one
    /// shard, nothing extra, and sizes within one of each other.
    fn assert_partition<T: Ord + Clone + std::fmt::Debug>(
        all: &[T],
        shards: &[Vec<T>],
        what: &str,
    ) {
        let mut seen: std::collections::BTreeMap<T, usize> = std::collections::BTreeMap::new();
        for (k, shard) in shards.iter().enumerate() {
            for item in shard {
                if let Some(prev) = seen.insert(item.clone(), k) {
                    panic!("{what}: {item:?} is in shard {prev} AND shard {k} (overlap)");
                }
            }
        }
        let mut want: Vec<T> = all.to_vec();
        want.sort();
        want.dedup();
        let got: Vec<T> = seen.keys().cloned().collect();
        assert_eq!(
            got, want,
            "{what}: union of shards != the whole set (gap or extra item)"
        );
        let sizes: Vec<usize> = shards.iter().map(Vec::len).collect();
        let (min, max) = (sizes.iter().min().copied(), sizes.iter().max().copied());
        if let (Some(min), Some(max)) = (min, max) {
            assert!(max - min <= 1, "{what}: unbalanced shard sizes {sizes:?}");
        }
    }

    fn split<T: Ord + Clone>(items: &[T], count: usize) -> Vec<Vec<T>> {
        (0..count)
            .map(|index| {
                let spec = if count == 1 {
                    ShardSpec::All
                } else {
                    ShardSpec::Slice { index, count }
                };
                select_shard(items.to_vec(), spec)
            })
            .collect()
    }

    #[test]
    fn shard_spec_unset_means_everything() {
        assert_eq!(parse_shard_spec(None, None), Ok(ShardSpec::All));
        assert_eq!(
            parse_shard_spec(Some(""), Some("  ")),
            Ok(ShardSpec::All),
            "blank = unset"
        );
        let items = vec!["c", "a", "b"];
        assert_eq!(select_shard(items, ShardSpec::All), vec!["a", "b", "c"]);
    }

    #[test]
    fn shard_spec_parses_valid_configs() {
        assert_eq!(
            parse_shard_spec(Some("0"), Some("2")),
            Ok(ShardSpec::Slice { index: 0, count: 2 })
        );
        assert_eq!(
            parse_shard_spec(Some(" 1 "), Some(" 2 ")),
            Ok(ShardSpec::Slice { index: 1, count: 2 }),
            "values are trimmed"
        );
        assert_eq!(
            parse_shard_spec(Some("2"), Some("3")),
            Ok(ShardSpec::Slice { index: 2, count: 3 })
        );
        assert_eq!(
            parse_shard_spec(Some("0"), Some("1")),
            Ok(ShardSpec::All),
            "1 shard = all"
        );
        for none in ["none", "NONE", " None "] {
            assert_eq!(
                parse_shard_spec(Some(none), None),
                Ok(ShardSpec::Skip),
                "{none:?}"
            );
            assert_eq!(
                parse_shard_spec(Some(none), Some("2")),
                Ok(ShardSpec::Skip),
                "{none:?}"
            );
        }
        assert_eq!(
            select_shard(vec![1, 2, 3], ShardSpec::Skip),
            Vec::<i32>::new()
        );
    }

    #[test]
    fn shard_spec_rejects_bad_configs() {
        for (shard, shards) in [
            (Some("0"), None),        // half a configuration
            (None, Some("2")),        // half a configuration
            (Some("2"), Some("2")),   // index out of range
            (Some("5"), Some("2")),   // index out of range
            (Some("0"), Some("0")),   // zero shards
            (Some("-1"), Some("2")),  // negative
            (Some("x"), Some("2")),   // non-numeric index
            (Some("0"), Some("two")), // non-numeric count
            (Some("1.0"), Some("2")), // not an integer
        ] {
            assert!(
                parse_shard_spec(shard, shards).is_err(),
                "shard={shard:?} shards={shards:?} must be rejected, not silently accepted"
            );
        }
    }

    #[test]
    fn shards_partition_synthetic_lists() {
        for len in 0..=41usize {
            // Insert in a scrambled order: the split must not depend on it.
            let items: Vec<String> = (0..len)
                .rev()
                .map(|i| format!("f{:03}.zap", (i * 7) % 97))
                .collect();
            for count in 1..=7usize {
                assert_partition(
                    &items,
                    &split(&items, count),
                    &format!("len={len} count={count}"),
                );
            }
        }
    }

    #[test]
    fn shard_split_is_order_independent() {
        let a = vec!["b", "d", "a", "c", "e"];
        let b = vec!["e", "c", "a", "d", "b"];
        for count in 1..=5usize {
            assert_eq!(split(&a, count), split(&b, count), "count={count}");
        }
        // Spot-check the documented rule: sorted index mod N.
        assert_eq!(
            select_shard(a.clone(), ShardSpec::Slice { index: 0, count: 2 }),
            vec!["a", "c", "e"]
        );
        assert_eq!(
            select_shard(a, ShardSpec::Slice { index: 1, count: 2 }),
            vec!["b", "d"]
        );
    }

    /// The real corpora the end-to-end runners shard: each splits into an exact
    /// partition for the shard counts CI may use. Reads the trees as they are
    /// checked in, so a new fixture is covered automatically.
    #[test]
    fn shards_partition_the_real_corpora() {
        let root = repo_root();
        let zap_files = |dir: &str| -> Vec<std::path::PathBuf> {
            let mut out = Vec::new();
            if let Ok(rd) = std::fs::read_dir(root.join(dir)) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().is_some_and(|x| x == "zap") {
                        out.push(p);
                    }
                }
            }
            out
        };
        let mut projects = Vec::new();
        if let Ok(rd) = std::fs::read_dir(root.join("tests/golden_projects")) {
            for e in rd.flatten() {
                let main = e.path().join("main.zap");
                if main.exists() {
                    projects.push(main);
                }
            }
        }
        let corpora = [
            ("tests/golden", zap_files("tests/golden")),
            ("tests/golden_projects", projects),
            ("tests/race", zap_files("tests/race")),
            ("tests/conformance", zap_files("tests/conformance")),
            ("tests/diff", zap_files("tests/diff")),
        ];
        assert!(
            corpora[0].1.len() > 100,
            "expected the golden corpus to be found under {}",
            root.display()
        );
        for (name, items) in &corpora {
            for count in 1..=4usize {
                assert_partition(
                    items,
                    &split(items, count),
                    &format!("{name} count={count}"),
                );
            }
        }
    }

    #[test]
    fn sensitive_jobs_never_exceeds_wide() {
        // The clamp is enforced in `sensitive_jobs()` against `golden_jobs()`;
        // verify the clamp arithmetic directly on representative widths.
        for wide in [1usize, 2, 4, 8, 32] {
            let default = wide.min(2);
            // Explicit request above the wide width is clamped down.
            assert_eq!(parse_jobs(Some("1000"), default).min(wide), wide);
            // Default never exceeds 2 and never exceeds the wide width.
            assert!(default <= 2 && default <= wide);
        }
    }
}
