//! The sema-ok ⇒ lowering-ok corpus gate (zaplang-io/zap#2621, epic #2620).
//!
//! A program that sema accepts must also lower. When it does not, the user gets
//! a late, usually unlocated `ZAP6001` (or a `ZAP4001` representation backstop)
//! instead of a located sema diagnostic, or a construct that is valid Zap is not
//! implemented. This gate runs the front end and then AST→ZIR lowering in
//! process (`zapc::sema_lower_check`, what `zap ir` does; no LLVM, no
//! subprocess) over a corpus:
//!
//! - every `tests/golden/*.zap`,
//! - every `tests/conformance/*.zap` and `tests/diff/*.zap`,
//! - every `tests/golden_projects/<name>/main.zap` (as a project, with its
//!   `ZAP_ZENV` sidecar when it has one),
//! - every `tests/sema_lower/*.zap`: focused probes for known gaps (from the
//!   #2616 audit) and positive guards that must keep lowering.
//!
//! A file fails the gate when sema reports no error but lowering returns an
//! error or panics (in a debug build the three generic lowering backstops panic
//! with "sema admitted this", see `zapc_ir::backstop_assertions_enabled`). A
//! failure is tolerated only when `tests/sema_lower_allowlist.txt` lists the file
//! with a substring of the message and the issue that tracks the gap. The gate
//! also fails when:
//!
//! - an allowlist entry no longer reproduces (the gap was fixed, so the fix PR
//!   must delete its line: the allowlist only shrinks),
//! - an allowlisted failing file has a lowering error no entry covers (a second
//!   gap hiding behind the first),
//! - a `tests/sema_lower/*.zap` probe is rejected by sema (it no longer tests
//!   the boundary: a type-2 fix turns it into a sema test; move it there),
//! - the allowlist grows past [`ALLOWLIST_CEILING`].
//!
//! Host-safe; runs on the `host (no LLVM)` CI leg with plain `cargo test`.
//! Run just this gate with `cargo test -p zapc --test sema_lower_gate`;
//! `ZAP_GATE_FILTER=<substring>` limits it to matching corpus files and
//! `ZAP_GATE_TIMING=1` prints each file's time. Policy:
//! `decisions/tooling/2621-sema-lower-gate.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use zapc::{sema_lower_check, SemaLowerOutcome};

/// The allowlist only shrinks. A fix PR deletes its lines and lowers this
/// ceiling to the new count (the gate fails until it does, so the ceiling never
/// drifts above the list). Raising it is a maintainer decision for a newly
/// filed gap issue, never a way to land a regression.
const ALLOWLIST_CEILING: usize = 85;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/driver has a two-level parent")
        .to_path_buf()
}

/// One corpus program: its repo-relative label (what the allowlist names), the
/// entry file, and its dependency package roots.
struct Entry {
    label: String,
    path: PathBuf,
    pkg_roots: Vec<PathBuf>,
}

fn zap_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "zap"))
        .collect();
    out.sort();
    out
}

/// The `ZAP_ZENV` of a golden project's `env` sidecar (`$PROJDIR` expanded),
/// as the package-search roots `zap ir` would use under it. Other sidecar keys
/// are run-time settings and do not affect sema or lowering.
fn project_pkg_roots(proj: &Path) -> Vec<PathBuf> {
    let Ok(env) = std::fs::read_to_string(proj.join("env")) else {
        return Vec::new();
    };
    for line in env.lines() {
        if let Some(v) = line.trim().strip_prefix("ZAP_ZENV=") {
            let v = v.replace("$PROJDIR", &proj.display().to_string());
            return zapc_pkg::zenv::module_search_paths(Some(&v), None, None);
        }
    }
    Vec::new()
}

fn corpus() -> Vec<Entry> {
    let root = repo_root();
    let rel = |p: &Path| {
        p.strip_prefix(&root)
            .expect("corpus file is under the repo")
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut out = Vec::new();
    for sub in [
        "tests/golden",
        "tests/conformance",
        "tests/diff",
        "tests/sema_lower",
    ] {
        for path in zap_files(&root.join(sub)) {
            out.push(Entry {
                label: rel(&path),
                path,
                pkg_roots: Vec::new(),
            });
        }
    }
    let projects = root.join("tests/golden_projects");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&projects)
        .expect("tests/golden_projects exists")
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.join("main.zap").is_file())
        .collect();
    dirs.sort();
    for proj in dirs {
        let path = proj.join("main.zap");
        out.push(Entry {
            label: rel(&path),
            pkg_roots: project_pkg_roots(&proj),
            path,
        });
    }
    out
}

/// What the gate saw for one file.
#[derive(Debug)]
enum Seen {
    SemaRejected(Vec<String>),
    Lowered,
    /// Lowering errors, or one panic message.
    Failed(Vec<String>),
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}

fn check(e: &Entry) -> Seen {
    let path = e.path.to_string_lossy().to_string();
    let roots = e.pkg_roots.clone();
    match panic::catch_unwind(AssertUnwindSafe(|| sema_lower_check(&path, roots))) {
        Ok(SemaLowerOutcome::SemaRejected(m)) => Seen::SemaRejected(m),
        Ok(SemaLowerOutcome::Lowered) => Seen::Lowered,
        Ok(SemaLowerOutcome::LowerFailed(m)) => Seen::Failed(m),
        Err(p) => Seen::Failed(vec![format!("panic: {}", panic_text(p))]),
    }
}

/// Run every entry on a small worker pool (sema + lowering is a few ms to a
/// few hundred ms a file; the prelude dominates). Large stacks: lowering
/// recurses on deeply nested programs.
fn run_all(entries: &[Entry]) -> Vec<Seen> {
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .min(8);
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Seen>>> = Mutex::new((0..entries.len()).map(|_| None).collect());
    // Backstop panics are expected (they are what the gate looks for); keep
    // their default stderr report out of the test output.
    let prev_hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    std::thread::scope(|s| {
        for _ in 0..workers {
            std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(s, || loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= entries.len() {
                        break;
                    }
                    let t0 = std::time::Instant::now();
                    let seen = check(&entries[i]);
                    if std::env::var_os("ZAP_GATE_TIMING").is_some() {
                        eprintln!(
                            "gate-timing {:>6} ms {}",
                            t0.elapsed().as_millis(),
                            entries[i].label
                        );
                    }
                    results.lock().unwrap()[i] = Some(seen);
                })
                .expect("spawn gate worker");
        }
    });
    panic::set_hook(prev_hook);
    results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|r| r.expect("every entry checked"))
        .collect()
}

/// One `tests/sema_lower_allowlist.txt` line:
/// `<repo-relative file> | <message substring> | #<issue>`.
#[derive(Debug)]
struct Allow {
    line: usize,
    file: String,
    needle: String,
}

fn parse_allowlist(text: &str) -> Result<Vec<Allow>, Vec<String>> {
    let mut out = Vec::new();
    let mut bad = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("# ") || line == "#" {
            continue;
        }
        let parts: Vec<&str> = line.split(" | ").map(str::trim).collect();
        let ok_issue = |s: &str| {
            s.strip_prefix('#')
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        };
        if parts.len() != 3 || parts[0].is_empty() || parts[1].is_empty() || !ok_issue(parts[2]) {
            bad.push(format!(
                "line {}: expected `<file> | <message substring> | #<issue>`, got `{raw}`",
                i + 1
            ));
            continue;
        }
        if !seen.insert((parts[0].to_string(), parts[1].to_string())) {
            bad.push(format!("line {}: duplicate entry `{raw}`", i + 1));
            continue;
        }
        out.push(Allow {
            line: i + 1,
            file: parts[0].to_string(),
            needle: parts[1].to_string(),
        });
    }
    if bad.is_empty() {
        Ok(out)
    } else {
        Err(bad)
    }
}

#[test]
fn allowlist_parser_rejects_malformed_lines() {
    assert!(parse_allowlist("# comment\n\n").unwrap().is_empty());
    let ok = parse_allowlist("tests/sema_lower/a.zap | msg with | bar | #12\n");
    assert!(ok.is_err(), "an extra ` | ` field is malformed");
    assert!(
        parse_allowlist("tests/x.zap | msg | 12\n").is_err(),
        "issue needs '#'"
    );
    assert!(
        parse_allowlist("tests/x.zap | msg | #\n").is_err(),
        "issue needs digits"
    );
    assert!(parse_allowlist("tests/x.zap | msg | #12a\n").is_err());
    assert!(
        parse_allowlist("tests/x.zap |  | #12\n").is_err(),
        "empty needle"
    );
    assert!(parse_allowlist("tests/x.zap | m | #1\ntests/x.zap | m | #2\n").is_err());
    let one = parse_allowlist("tests/x.zap | m|n | #7\n").unwrap();
    assert_eq!(one[0].needle, "m|n", "a bare '|' inside the needle is kept");
}

// Lowering is the same with and without the LLVM backend, so the host leg
// (every PR) runs the gate and the codegen legs skip it to save action minutes
// (decisions/tooling/2621-sema-lower-gate.md). `cargo test -p zapc --test
// sema_lower_gate -- --ignored` still runs it on a codegen build.
#[test]
#[cfg_attr(
    feature = "codegen",
    ignore = "runs on the host (no LLVM) leg; lowering does not depend on codegen"
)]
fn sema_ok_implies_lowering_ok() {
    let root = repo_root();
    let allow_path = root.join("tests/sema_lower_allowlist.txt");
    let text = std::fs::read_to_string(&allow_path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", allow_path.display()));
    let allow = match parse_allowlist(&text) {
        Ok(a) => a,
        Err(bad) => panic!(
            "malformed tests/sema_lower_allowlist.txt:\n  {}",
            bad.join("\n  ")
        ),
    };

    // `ZAP_GATE_FILTER=<substring>` checks only the corpus files whose label
    // contains it (and only their allowlist lines), for a quick local loop. The
    // allowlist-size ratchet and the corpus-size sanity check are skipped then.
    let filter = std::env::var("ZAP_GATE_FILTER")
        .ok()
        .filter(|f| !f.is_empty());
    let mut entries = corpus();
    let mut allow = allow;
    if let Some(f) = &filter {
        entries.retain(|e| e.label.contains(f.as_str()));
        allow.retain(|a| a.file.contains(f.as_str()));
    }
    let seen = run_all(&entries);

    let mut by_label: BTreeMap<&str, &Seen> = BTreeMap::new();
    for (e, s) in entries.iter().zip(&seen) {
        by_label.insert(&e.label, s);
    }
    let mut problems: Vec<String> = Vec::new();

    // 1. Every lowering failure is fully covered by allowlist entries.
    for (label, s) in &by_label {
        let Seen::Failed(msgs) = s else { continue };
        for m in msgs {
            let covered = allow
                .iter()
                .any(|a| a.file == *label && m.contains(&a.needle));
            if !covered {
                problems.push(format!(
                    "{label}: sema accepted it but lowering failed:\n      {m}\n    \
                     fix sema or lowering, or (for a filed gap) add\n      \
                     {label} | <message substring> | #<issue>\n    \
                     to tests/sema_lower_allowlist.txt"
                ));
            }
        }
    }

    // 2. Every allowlist entry still reproduces.
    for a in &allow {
        match by_label.get(a.file.as_str()) {
            None => problems.push(format!(
                "allowlist line {}: `{}` is not in the corpus (renamed or deleted?)",
                a.line, a.file
            )),
            Some(Seen::Failed(msgs)) if msgs.iter().any(|m| m.contains(&a.needle)) => {}
            Some(other) => problems.push(format!(
                "allowlist line {}: stale entry `{} | {}`: it no longer reproduces \
                 (now {}). Delete the line and lower ALLOWLIST_CEILING.",
                a.line,
                a.file,
                a.needle,
                match other {
                    Seen::Lowered => "lowers".to_string(),
                    Seen::SemaRejected(m) => format!("sema rejects it: {}", m.join("; ")),
                    Seen::Failed(m) => format!("fails differently: {}", m.join("; ")),
                }
            )),
        }
    }

    // 3. A boundary probe must stay sema-valid input.
    for (label, s) in &by_label {
        if let (true, Seen::SemaRejected(m)) = (label.starts_with("tests/sema_lower/"), s) {
            problems.push(format!(
                "{label}: sema now rejects this probe ({}). It no longer tests the \
                 sema/lowering boundary: turn it into a sema test (crates/sema/tests) \
                 and delete it and its allowlist lines.",
                m.join("; ")
            ));
        }
    }

    // 4. The allowlist only shrinks.
    if filter.is_some() {
        // A filtered run sees only part of the allowlist.
    } else if allow.len() > ALLOWLIST_CEILING {
        problems.push(format!(
            "tests/sema_lower_allowlist.txt has {} entries, above ALLOWLIST_CEILING = {}. \
             The allowlist only shrinks; fix the new gap instead.",
            allow.len(),
            ALLOWLIST_CEILING
        ));
    } else if allow.len() < ALLOWLIST_CEILING {
        problems.push(format!(
            "tests/sema_lower_allowlist.txt shrank to {} entries: lower ALLOWLIST_CEILING \
             in crates/driver/tests/sema_lower_gate.rs from {} to {}.",
            allow.len(),
            ALLOWLIST_CEILING,
            allow.len()
        ));
    }

    // The gate must actually see a corpus (a path mistake would pass vacuously).
    let lowered = seen.iter().filter(|s| matches!(s, Seen::Lowered)).count();
    assert!(
        filter.is_some() || (entries.len() > 500 && lowered > 300),
        "corpus looks empty: {} files, {lowered} lowered",
        entries.len()
    );

    assert!(
        problems.is_empty(),
        "sema→lowering gate (#2621): {} problem(s) over {} files:\n  {}",
        problems.len(),
        entries.len(),
        problems.join("\n  ")
    );
}
