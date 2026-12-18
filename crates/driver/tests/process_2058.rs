//! `process` behaviour from epic zaplang-io/zap#2058 (PR 1) that a
//! stdout-capturing golden cannot observe, because it depends on what the
//! program's own stdin / stdout / stderr and descriptor table hold:
//!
//! - #2048: an omitted `input` inherits the parent's stdin, an explicit `""`
//!   gives the child EOF; `merge_stderr` without capture sends the child's
//!   stderr to the parent's stdout (`run`, `check_run`, `run_shell`, `Popen`).
//! - #2049: `Popen` streams are inherited by default (stdout, stderr, stdin),
//!   and a child writing more than a pipe buffer to an inherited stream never
//!   blocks `wait()`.
//! - #2046: a descriptor the program inherited or opened (fd 7 here) is not
//!   passed on to its children (`run_shell` and `Popen`).
//! - #2047: a child of a program that subscribed to SIGTERM can be terminated.
//!
//! Requires the `codegen` feature (a real native build), like `io_process_1790`.

#![cfg(feature = "codegen")]
#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn scratch(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("process2058-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// Build `source` into a native binary in `dir` and return its path.
fn build(dir: &Path, name: &str, source: &str) -> PathBuf {
    let zap = dir.join(format!("{name}.zap"));
    let exe = dir.join(name);
    std::fs::write(&zap, source).expect("write fixture");
    let out = Command::new(env!("CARGO_BIN_EXE_zapc"))
        .arg("build")
        .arg(&zap)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("zapc build");
    assert!(
        out.status.success(),
        "zapc build {name} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

/// Run `exe mode` with `stdin_data` on a pipe, capturing stdout and stderr.
fn run_with_stdin(exe: &Path, mode: &str, stdin_data: &str) -> Output {
    let mut child = Command::new(exe)
        .arg(mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn fixture");
    {
        let mut stdin = child.stdin.take().expect("stdin");
        stdin.write_all(stdin_data.as_bytes()).expect("feed stdin");
    }
    child.wait_with_output().expect("wait fixture")
}

const STREAMS: &str = r#"import process
import sys

def main():
    str mode = sys.argv[1]
    if mode == "run-inherit-stdin":
        auto r = process.run(["/bin/cat"], capture_output=True, text=True)
        print("[" + r.stdout + "]")
    if mode == "run-empty-input":
        auto r = process.run(["/bin/cat"], input="", capture_output=True, text=True)
        print("[" + r.stdout + "]")
    if mode == "check-empty-input":
        auto r = process.check_run(["/bin/cat"], input="", capture_output=True, text=True)
        print("[" + r.stdout + "]")
    if mode == "shell-empty-input":
        auto r = process.run_shell("cat", input="", capture_output=True, text=True)
        print("[" + r.stdout + "]")
    if mode == "run-given-input":
        auto r = process.run(["/bin/cat"], input="given", capture_output=True, text=True)
        print("[" + r.stdout + "]")
    if mode == "merge-uncaptured":
        process.run_shell("echo oops 1>&2", capture_output=False, merge_stderr=True)
        process.run(["/bin/sh", "-c", "echo run-err 1>&2"], capture_output=False, merge_stderr=True)
        process.check_run(["/bin/sh", "-c", "echo check-err 1>&2"], capture_output=False, merge_stderr=True)
    if mode == "uncaptured":
        process.run_shell("echo to-out; echo to-err 1>&2", capture_output=False)
    if mode == "popen-merge-inherited":
        auto p = process.Popen(["/bin/sh", "-c", "echo popen-err 1>&2"], merge_stderr=True)
        p.wait()
    if mode == "popen-inherit":
        auto p = process.Popen(["/bin/sh", "-c", "cat; echo popen-out; echo popen-err 1>&2"])
        print(p.wait())
    if mode == "popen-large-inherited":
        auto p = process.Popen(["/bin/sh", "-c", "head -c 200000 /dev/zero | tr '\\0' x"])
        print(p.wait())
"#;

#[test]
fn omitted_input_inherits_stdin_and_empty_input_is_eof() {
    let dir = scratch("stdin");
    let exe = build(&dir, "streams", STREAMS);
    let out = run_with_stdin(&exe, "run-inherit-stdin", "LEAKED\n");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "[LEAKED\n]\n");
    for mode in ["run-empty-input", "check-empty-input", "shell-empty-input"] {
        let out = run_with_stdin(&exe, mode, "LEAKED\n");
        assert!(out.status.success(), "{mode}: {out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "[]\n", "{mode}");
    }
    let out = run_with_stdin(&exe, "run-given-input", "LEAKED\n");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "[given]\n");
}

#[test]
fn merge_stderr_follows_an_uncaptured_stdout() {
    let dir = scratch("merge");
    let exe = build(&dir, "streams", STREAMS);
    let out = run_with_stdin(&exe, "merge-uncaptured", "");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "oops\nrun-err\ncheck-err\n"
    );
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");

    let out = run_with_stdin(&exe, "popen-merge-inherited", "");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "popen-err\n");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");

    // Without merge_stderr each stream keeps its own destination.
    let out = run_with_stdin(&exe, "uncaptured", "");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "to-out\n");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "to-err\n");
}

#[test]
fn popen_streams_are_inherited_by_default() {
    let dir = scratch("inherit");
    let exe = build(&dir, "streams", STREAMS);
    let out = run_with_stdin(&exe, "popen-inherit", "from-parent\n");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "from-parent\npopen-out\n0\n"
    );
    assert_eq!(String::from_utf8_lossy(&out.stderr), "popen-err\n");

    // More than a pipe buffer to an inherited stdout: wait() returns.
    let out = run_with_stdin(&exe, "popen-large-inherited", "");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(out.stdout.len(), 200000 + 2, "x * 200000 then \"0\\n\"");
    assert!(out.stdout[..200000].iter().all(|&b| b == b'x'));
    assert_eq!(&out.stdout[200000..], b"0\n");
}

const FDS: &str = r#"import process

def main():
    auto r = process.run_shell("if [ -e /dev/fd/7 ]; then echo fd7-inherited; else echo fd7-absent; fi", capture_output=True, text=True)
    print(r.stdout.strip())
    auto p = process.Popen(["/bin/sh", "-c", "if [ -e /dev/fd/7 ]; then echo popen-fd7-inherited; else echo popen-fd7-absent; fi"], stdout=process.PIPE)
    print(str(p.read_stdout_all(), "utf-8").strip())
    p.wait()
"#;

#[test]
fn children_do_not_inherit_other_descriptors() {
    let dir = scratch("fds");
    let exe = build(&dir, "fds", FDS);
    // Give the program an fd 7 that is NOT close-on-exec, as a shell would.
    let out = Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"exec 7</dev/null; "$0""#)
        .arg(&exe)
        .output()
        .expect("run fds fixture");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "fd7-absent\npopen-fd7-absent\n"
    );
}

const SIGTERM: &str = r#"import process
import signal

def main():
    auto ch = signal.notify(Signal.SIGTERM)
    auto p = process.Popen(["/bin/sleep", "30"])
    p.terminate()
    print(p.wait())
    auto r = process.run_shell("kill -TERM $$; echo survived")
    print(r.returncode)
    print(len(r.stdout))
"#;

#[test]
fn a_sigterm_subscription_does_not_reach_children() {
    let dir = scratch("sigterm");
    let exe = build(&dir, "sigterm", SIGTERM);
    let start = std::time::Instant::now();
    let out = Command::new(&exe).output().expect("run sigterm fixture");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "-15\n-15\n0\n");
    assert!(
        start.elapsed() < std::time::Duration::from_secs(20),
        "terminate() must not wait for the 30 s sleep"
    );
}
