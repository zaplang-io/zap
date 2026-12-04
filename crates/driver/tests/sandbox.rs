//! Confinement tests for the build-time sandbox substrate (FFI-7a-1, #2323).
//!
//! Each test spawns `zap __sandbox-selftest <op> …`, which applies a [`Policy`]
//! to itself and then attempts one operation, printing `<op>: <OUTCOME>`. The
//! guarantees are behavioral, so the assertions here *are* the spec:
//!
//! * a sandboxed process cannot open a network socket (`net: DENIED`),
//! * cannot spawn a program (`exec: DENIED`),
//! * cannot write outside the one declared `write_dir`, or read outside the
//!   declared read-set (`write`/`read: DENIED`), while
//! * ordinary compute, and writes/reads *inside* the policy, still work.
//!
//! Linux-only (the only backend #2323 ships). `net`/`exec` rely only on seccomp
//! and run on any Linux host; the filesystem tests need Landlock and skip on a
//! kernel without it (the authoritative full-stack run is the zap-ci box). The
//! `host (no LLVM)` CI leg is ubuntu, so these run there without a codegen build.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A fresh, unique directory under the test tmpdir (tests run on parallel
/// threads in one process, so `process::id()` alone is not unique).
fn unique_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("sandbox-{tag}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&p).expect("create test dir");
    p
}

/// True iff this host can enforce the Landlock filesystem layer; the fs tests
/// skip when it cannot.
fn landlock_ready() -> bool {
    zapc::sandbox::available().landlock
}

/// Run one selftest operation and return its trimmed result line.
fn selftest(op: &str, write_dir: &Path, reads: &[&Path], target: Option<&Path>) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zap"));
    cmd.arg("__sandbox-selftest")
        .arg(op)
        .arg("--write-dir")
        .arg(write_dir);
    for r in reads {
        cmd.arg("--read").arg(r);
    }
    if let Some(t) = target {
        cmd.arg("--target").arg(t);
    }
    let out = cmd.output().expect("spawn __sandbox-selftest");
    assert!(
        out.status.success(),
        "selftest exited non-zero ({:?}); stderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn compute_is_allowed() {
    // The sandbox denies capabilities, not CPU: ordinary computation still runs.
    let wd = unique_dir("compute");
    let line = selftest("compute", &wd, &[], None);
    assert!(line.starts_with("compute: OK"), "got {line:?}");
}

#[test]
fn network_is_denied() {
    // seccomp blocks `socket`, so no socket can be created (not merely refused).
    let wd = unique_dir("net");
    assert_eq!(selftest("net", &wd, &[], None), "net: DENIED");
}

#[test]
fn exec_is_denied() {
    // seccomp blocks `execve`, so spawning a program fails before the child runs.
    let wd = unique_dir("exec");
    assert_eq!(selftest("exec", &wd, &[], None), "exec: DENIED");
}

#[test]
fn write_inside_write_dir_is_allowed() {
    if !landlock_ready() {
        eprintln!("skip write_inside_write_dir_is_allowed: Landlock unavailable on this host");
        return;
    }
    let wd = unique_dir("w-in");
    let target = wd.join("out.txt");
    assert_eq!(selftest("write", &wd, &[], Some(&target)), "write: OK");
}

#[test]
fn write_outside_write_dir_is_denied() {
    if !landlock_ready() {
        eprintln!("skip write_outside_write_dir_is_denied: Landlock unavailable on this host");
        return;
    }
    let wd = unique_dir("w-out");
    // A sibling directory that is NOT the declared write_dir.
    let elsewhere = unique_dir("w-out-elsewhere");
    let target = elsewhere.join("escape.txt");
    assert_eq!(selftest("write", &wd, &[], Some(&target)), "write: DENIED");
}

#[test]
fn read_inside_read_set_is_allowed() {
    if !landlock_ready() {
        eprintln!("skip read_inside_read_set_is_allowed: Landlock unavailable on this host");
        return;
    }
    let wd = unique_dir("r-in");
    let src = unique_dir("r-in-src");
    let file = src.join("data.txt");
    std::fs::write(&file, b"hello").expect("seed readable file");
    assert_eq!(selftest("read", &wd, &[&src], Some(&file)), "read: OK");
}

#[test]
fn read_outside_read_set_is_denied() {
    if !landlock_ready() {
        eprintln!("skip read_outside_read_set_is_denied: Landlock unavailable on this host");
        return;
    }
    let wd = unique_dir("r-out");
    let declared = unique_dir("r-out-declared");
    // The target lives outside both write_dir and the declared read-set.
    let elsewhere = unique_dir("r-out-elsewhere");
    let file = elsewhere.join("secret.txt");
    std::fs::write(&file, b"secret").expect("seed secret file");
    assert_eq!(
        selftest("read", &wd, &[&declared], Some(&file)),
        "read: DENIED"
    );
}
