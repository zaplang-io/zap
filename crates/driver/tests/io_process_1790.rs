//! Process-level io behaviour from the stdlib(io) epic (zaplang-io/zap#1790)
//! that a stdout-capturing golden cannot observe, because it depends on how the
//! process ends or on what its stdout / stderr are connected to:
//!
//! - #1800: an `io.writer` that is never closed is flushed at a normal return,
//!   at `sys.exit` and after an uncaught exception; `os._exit` skips it.
//! - #1801: with stdout a closed pipe (`prog | head -1`), `print`, `sys.write`
//!   and `print(file=stdout)` raise a catchable `BrokenPipeError` instead of the
//!   process dying from SIGPIPE; a failed exit-time flush ends with status 120
//!   (CPython's status); children start with the default SIGPIPE disposition;
//!   `signal.notify(Signal.SIGPIPE)` keeps working.
//! - #1803: `print`, `sys.write`, `print(file=1|2)`, `io.write(1|2)`, an
//!   `io.writer(1)` and the `input()` prompt reach a shared stdout / stderr
//!   destination in program order.
//!
//! Requires the `codegen` feature (a real native build), like `signals.rs`.

#![cfg(feature = "codegen")]
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn scratch(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("io1790-{tag}-{}", std::process::id()));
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

#[test]
fn unclosed_writers_are_flushed_at_every_kind_of_exit() {
    let dir = scratch("exit_flush");
    let exe = build(
        &dir,
        "exit_flush",
        r#"import io
import os
import sys

def main():
    str mode = sys.argv[1]
    auto a = io.writer(io.open("a.txt", "w"))
    auto b = io.writer(io.open("b.txt", "w"))
    a.write("alpha")
    b.write("beta")
    # never closed, never flushed
    if mode == "exit":
        sys.exit(7)
    if mode == "raise":
        raise ValueError("uncaught")
    if mode == "raw":
        os._exit(3)
    if mode == "spawned":
        scope:
            spawn exit_from_coroutine()
    print("returned")

def exit_from_coroutine():
    sys.exit(9)
"#,
    );
    for (mode, status, flushed) in [
        ("return", 0, true),
        ("exit", 7, true),
        ("raise", 1, true),
        ("spawned", 9, true),
        ("raw", 3, false),
    ] {
        let _ = std::fs::remove_file(dir.join("a.txt"));
        let _ = std::fs::remove_file(dir.join("b.txt"));
        let out = Command::new(&exe)
            .current_dir(&dir)
            .arg(mode)
            .output()
            .expect("run exit_flush");
        assert_eq!(out.status.code(), Some(status), "{mode}: {out:?}");
        let a = std::fs::read_to_string(dir.join("a.txt")).unwrap();
        let b = std::fs::read_to_string(dir.join("b.txt")).unwrap();
        if flushed {
            assert_eq!((a.as_str(), b.as_str()), ("alpha", "beta"), "{mode}");
        } else {
            assert_eq!(
                (a.as_str(), b.as_str()),
                ("", ""),
                "{mode}: os._exit skips the flush"
            );
        }
        if mode == "raise" {
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("uncaught"),
                "{mode}: {out:?}"
            );
        }
    }
}

/// Start `exe mode` with stdout piped, read one line, close our read end and
/// let the child carry on writing into the dead pipe. Returns the exit status
/// and the child's stderr.
fn run_into_closed_stdout(exe: &Path, mode: &str) -> (std::process::ExitStatus, String) {
    let mut child = Command::new(exe)
        .arg(mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn closed-stdout fixture");
    {
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut first = String::new();
        stdout.read_line(&mut first).expect("first line");
        assert_eq!(first, "ready\n", "{mode}");
        // dropping `stdout` closes the only read end
    }
    // release the child: it now writes into a pipe with no reader
    child.stdin.take().unwrap().write_all(b"go\n").unwrap();
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    (child.wait().unwrap(), stderr)
}

#[test]
fn writing_to_a_closed_stdout_raises_broken_pipe_instead_of_killing() {
    let dir = scratch("closed_stdout");
    let exe = build(
        &dir,
        "closed_stdout",
        r#"import os
import sys

def flood(str mode):
    for i in range(200000):
        if mode == "print":
            print(i)
        elif mode == "sys.write":
            sys.write(sys.stdout(), str(i) + "\n")
        elif mode == "print-file":
            print(i, file=sys.stdout_fd())
        elif mode == "print-flush":
            print(i, flush=True)

def main():
    str mode = sys.argv[1]
    print("ready", flush=True)
    auto _go = input()
    if mode == "uncaught":
        flood("print")
        return
    try:
        flood(mode)
        sys.write(sys.stderr(), "no error\n")
    except BrokenPipeError as e:
        sys.write(sys.stderr(), "caught BrokenPipeError errno=" + str(e.errno.unwrap()) + "\n")
    if mode == "print":
        # leave without touching stdout again
        os._exit(5)
"#,
    );
    for mode in ["print", "sys.write", "print-file", "print-flush"] {
        let (status, stderr) = run_into_closed_stdout(&exe, mode);
        assert_eq!(
            status.signal(),
            None,
            "{mode}: killed by a signal: {stderr}"
        );
        assert!(
            stderr.contains("caught BrokenPipeError errno=32"),
            "{mode}: {stderr}"
        );
        if mode == "print" {
            assert_eq!(status.code(), Some(5), "{mode}: {stderr}");
        } else {
            // whatever is still buffered for stdout cannot be flushed at exit:
            // CPython's exit status for that is 120; nothing left -> 0.
            assert!(
                matches!(status.code(), Some(0) | Some(120)),
                "{mode}: {status:?} {stderr}"
            );
        }
    }
    // uncaught: the report goes to stderr and the process exits normally
    // (status 1, or 120 when the exit-time flush of stdout also fails).
    let (status, stderr) = run_into_closed_stdout(&exe, "uncaught");
    assert_eq!(
        status.signal(),
        None,
        "uncaught: killed by a signal: {stderr}"
    );
    assert!(
        matches!(status.code(), Some(1) | Some(120)),
        "uncaught: {status:?} {stderr}"
    );
    // Zap's uncaught-exception report is "Uncaught exception: <message>" (it
    // does not name the class), and the message is the EPIPE description.
    assert!(
        stderr.contains("Uncaught exception: print: Broken pipe"),
        "uncaught: {stderr}"
    );
}

#[test]
fn children_start_with_the_default_sigpipe_disposition() {
    let dir = scratch("child_sigpipe");
    let exe = build(
        &dir,
        "child_sigpipe",
        r#"import io
import os
import process

def main():
    # A shell that sends itself SIGPIPE dies from it only if the disposition
    # it inherited is the default one (an inherited ignore cannot be undone).
    auto r = process.run(["/bin/sh", "-c", "kill -PIPE $$; echo survived"], capture_output=True, text=True)
    print("process.run survived=" + str("survived" in r.stdout))
    int64 status = os.system("kill -PIPE $$; echo survived > system.txt")
    print("os.system wrote=" + str("system.txt" in os.listdir(".")))
    int64 pid = os.posix_spawn("/bin/sh", ["sh", "-c", "kill -PIPE $$; echo survived > spawn.txt"], dict[str, str]())
    auto _p, _s = os.waitpid(pid, 0)
    print("posix_spawn wrote=" + str("spawn.txt" in os.listdir(".")))
    # the parent itself still turns a broken pipe into an exception
    auto r, w = os.pipe()
    os.close(r)
    try:
        io.write(w, "x")
    except BrokenPipeError:
        print("parent: BrokenPipeError")
"#,
    );
    let out = Command::new(&exe)
        .current_dir(&dir)
        .output()
        .expect("run child_sigpipe");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "process.run survived=False\nos.system wrote=False\nposix_spawn wrote=False\nparent: BrokenPipeError\n"
    );
}

#[test]
fn exec_resets_sigpipe_for_the_new_image() {
    let dir = scratch("exec_sigpipe");
    let exe = build(
        &dir,
        "exec_sigpipe",
        r#"import os

def main():
    os.execv("/bin/sh", ["sh", "-c", "kill -PIPE $$; echo survived"])
"#,
    );
    let out = Command::new(&exe)
        .current_dir(&dir)
        .output()
        .expect("run exec_sigpipe");
    assert_eq!(out.status.signal(), Some(13), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
}

#[test]
fn a_sigpipe_subscription_still_receives_the_signal() {
    let dir = scratch("notify_sigpipe");
    let exe = build(
        &dir,
        "notify_sigpipe",
        r#"import os
import signal

def main():
    auto ch = signal.notify(Signal.SIGPIPE)
    os.kill(os.getpid(), 13)
    auto s = <-ch
    print("received " + str(s == Signal.SIGPIPE))
"#,
    );
    let out = Command::new(&exe).output().expect("run notify_sigpipe");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "received True\n");
}

const ORDER_SOURCE: &str = r#"import io
import sys

def main():
    print("a")
    sys.write(sys.stdout(), "b\n")
    print("c", file=sys.stdout_fd())
    io.write(1, "d\n")
    print("e", file=sys.stderr_fd())
    sys.write(sys.stderr(), "f\n")
    io.write(2, "g\n")
    auto w = io.writer(1)
    w.write("h\n")
    w.flush()
    print("i")
    auto name = input("prompt> ")
    print("j " + name)
    auto ew = io.writer(2)
    ew.write("k\n")
    ew.flush()
    print("l", end="")
"#;

#[test]
fn stdout_and_stderr_paths_keep_program_order_on_a_shared_file() {
    let dir = scratch("order_file");
    let exe = build(&dir, "order", ORDER_SOURCE);
    let log = dir.join("both.log");
    let file = std::fs::File::create(&log).unwrap();
    let mut child = Command::new(&exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::from(file.try_clone().unwrap()))
        .stderr(Stdio::from(file))
        .spawn()
        .expect("run order");
    child.stdin.take().unwrap().write_all(b"zap\n").unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "a\nb\nc\nd\ne\nf\ng\nh\ni\nprompt> j zap\nk\nl"
    );
}

#[test]
fn stdout_paths_keep_program_order_through_a_pipe() {
    let dir = scratch("order_pipe");
    let exe = build(&dir, "order", ORDER_SOURCE);
    let mut child = Command::new(&exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run order");
    child.stdin.take().unwrap().write_all(b"zap\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "a\nb\nc\nd\nh\ni\nprompt> j zap\nl"
    );
    assert_eq!(String::from_utf8_lossy(&out.stderr), "e\nf\ng\nk\n");
}

#[test]
fn stdin_iterates_lines_and_stream_objects_keep_order() {
    // #1805: `for line in sys.stdin()` yields lines (it used to iterate the
    // reader handle's internal bytes); #1811: the stdout / stderr objects and
    // print(file=<object>) share print's ordering.
    let dir = scratch("stdin_lines");
    let exe = build(
        &dir,
        "stdin_lines",
        r#"import io
import sys

def main():
    int64 n = 0
    for line in sys.stdin():
        n = n + 1
        print(repr(line))
        if n == 2:
            break
    print(repr(sys.stdin().readline()))
    for line in io.lines(sys.stdin()):
        print("rest " + repr(line))
    print(repr(io.readline(sys.stdin())))
    auto out = sys.stdout()
    auto err = sys.stderr()
    print("p1")
    out.write("w1\n")
    print("p2", file=out)
    err.write("e1\n")
    print("e2", file=err, flush=True)
    print("p3", file=1)
    print("p4", end="")
"#,
    );
    let log = dir.join("both.log");
    let file = std::fs::File::create(&log).unwrap();
    let mut child = Command::new(&exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::from(file.try_clone().unwrap()))
        .stderr(Stdio::from(file))
        .spawn()
        .expect("run stdin_lines");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"first\nsecond\nthird\n\nlast-no-newline")
        .unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "'first\\n'\n'second\\n'\n'third\\n'\nrest '\\n'\nrest 'last-no-newline'\n''\n\
         p1\nw1\np2\ne1\ne2\np3\np4"
    );
}
