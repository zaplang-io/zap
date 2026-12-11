//! Signal fault-handler integration test (ticket #77, D-0058).
//!
//! The fault crash handler (SIGSEGV/SIGFPE/SIGBUS/SIGILL) prints a diagnostic
//! report — faulting signal/address, offending coroutine, backtrace — and then
//! RE-RAISES the default disposition so the process dies with the correct
//! signal status (and a core, if enabled). Because the process is killed by a
//! signal rather than exiting with a code, this cannot use the stdout/exit-code
//! golden harness (`status.code()` is `None` under signal death); it is checked
//! here instead.
//!
//! Requires the `llvm` feature and an LLVM toolchain (run in the dev container,
//! `make docker-test`).

#![cfg(feature = "codegen")]

use std::io::Write;
use std::process::Command;

/// Compile a tiny Zap program that triggers a SIGSEGV via the internal
/// `__raise_signal` test hook to a native binary, run THAT binary directly, and
/// assert the crash handler reported the fault and the process died from the
/// signal. (Running via `zapc run` would hide the signal death: it executes the
/// compiled binary as a subprocess and maps its signal death to its own exit 1.)
#[test]
fn fault_signal_prints_crash_report() {
    let src = "def main() -> int64:\n    __raise_signal(11)\n    return 0\n";
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let zap = dir.join("fault_signal.zap");
    {
        let mut f = std::fs::File::create(&zap).expect("create temp .zap");
        f.write_all(src.as_bytes()).expect("write temp .zap");
    }
    let exe = dir.join("fault_signal_bin");

    let bin = env!("CARGO_BIN_EXE_zapc");
    let build = Command::new(bin)
        .arg("build")
        .arg(&zap)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("zapc build");
    assert!(
        build.status.success(),
        "zapc build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    // Run the native binary directly so a signal death reaches us unmodified.
    let output = Command::new(&exe).output().expect("run fault binary");

    let stderr = String::from_utf8_lossy(&output.stderr);
    // The crash handler's report must name the signal.
    assert!(
        stderr.contains("zap fatal: SIGSEGV"),
        "expected a SIGSEGV crash report in stderr, got:\n{stderr}"
    );
    assert!(
        stderr.contains("backtrace:"),
        "expected a backtrace in the crash report, got:\n{stderr}"
    );

    // The process must have died from the signal (re-raised default), not
    // exited with a normal code.
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            output.status.signal(),
            Some(11),
            "expected death by SIGSEGV (signal 11); status = {:?}",
            output.status
        );
    }
}

#[test]
fn imported_handler_has_an_exception_boundary() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("imported_signal_handler");
    std::fs::create_dir_all(&dir).expect("create signal fixture directory");
    let zap = dir.join("main.zap");
    let exe = dir.join(format!("main{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(
        dir.join("handler.zap"),
        r#"@on_signal(Signal.SIGTERM)
def on_term():
    raise ValueError("imported signal handler failed")
"#,
    )
    .expect("write imported signal handler");
    std::fs::write(
        &zap,
        r#"import handler
import time

def main():
    gc.collect()
    __raise_signal(15)
    __signal_drain()
    time.sleep_for(time.seconds(5))
"#,
    )
    .expect("write imported-handler fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_zapc"))
        .arg("build")
        .arg(&zap)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("build imported-handler fixture");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let output = Command::new(&exe)
        .output()
        .expect("run imported-handler fixture");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("imported signal handler failed"),
        "{output:?}"
    );
}

#[cfg(unix)]
#[test]
fn scope_restores_sigterm_on_all_exit_paths() {
    use std::os::unix::process::ExitStatusExt;

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let bin = env!("CARGO_BIN_EXE_zapc");
    let helpers = r#"import time
import sys

def wait_for_deadline():
    time.sleep_for(time.seconds(10))

def wait_for_signal(channel[int64] ready, channel[int64] handled):
    auto hold = channel[int64]()
    try:
        scope(cancel_on=[Signal.SIGTERM]):
            ready <- 1
            auto unused = <-hold
    except Cancelled:
        handled <- 1

"#;
    let scopes = [
        (
            "normal",
            "    scope(cancel_on=[Signal.SIGTERM]):\n        pass\n",
        ),
        (
            "exception",
            r#"    try:
        scope(cancel_on=[Signal.SIGTERM]):
            raise ValueError("leave")
    except ValueError:
        pass
"#,
        ),
        (
            "timeout",
            r#"    try:
        scope(cancel_on=[Signal.SIGTERM], timeout=100, grace=1000):
            spawn wait_for_deadline()
    except ScopeTimeout:
        sys.write(sys.stderr(), "deadline reached")
"#,
        ),
        (
            "nested",
            r#"    scope(cancel_on=[Signal.SIGTERM]):
        scope(cancel_on=[Signal.SIGTERM]):
            pass
        __raise_signal(15)
        __signal_drain()
    sys.write(sys.stderr(), "remaining scope handled the first signal")
"#,
        ),
        (
            "concurrent",
            r#"    auto ready = channel[int64]()
    auto handled = channel[int64]()
    scope(timeout=3000):
        spawn wait_for_signal(ready, handled)
        assert <-ready == 1
        scope(cancel_on=[Signal.SIGTERM]):
            pass
        __raise_signal(15)
        __signal_drain()
        assert <-handled == 1
    sys.write(sys.stderr(), "remaining scope handled the first signal")
"#,
        ),
    ];
    for (name, scope) in scopes {
        let zap = dir.join(format!("restore_sigterm_{name}.zap"));
        let exe = dir.join(format!("restore_sigterm_{name}"));
        std::fs::write(
            &zap,
            format!("{helpers}def main():\n{scope}    __raise_signal(15)\n    __signal_drain()\n"),
        )
        .expect("write scope signal repro");
        let build = Command::new(bin)
            .arg("build")
            .arg(&zap)
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("build scope signal repro");
        assert!(
            build.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let output = Command::new(&exe).output().expect("run scope signal repro");
        assert_eq!(output.status.signal(), Some(15), "{name}: {output:?}");
        match name {
            "timeout" => assert_eq!(output.stderr, b"deadline reached"),
            "nested" | "concurrent" => {
                assert_eq!(output.stderr, b"remaining scope handled the first signal");
            }
            "normal" => {
                let inherited = Command::new("sh")
                    .args(["-c", r#"trap '' TERM; exec "$1""#, "sh"])
                    .arg(&exe)
                    .output()
                    .expect("run scope with an inherited SIGTERM ignore disposition");
                assert!(inherited.status.success(), "{inherited:?}");
            }
            _ => {}
        }
    }
}

#[cfg(unix)]
#[test]
fn unsubscribed_sigint_uses_the_os_disposition() {
    use std::os::unix::process::ExitStatusExt;

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let zap = dir.join("signal_sigint_default.zap");
    let exe = dir.join("signal_sigint_default");
    std::fs::write(
        &zap,
        "def main():\n    try:\n        __raise_signal(2)\n    finally:\n        print(\"unreachable cleanup\")\n",
    )
    .expect("write SIGINT repro");
    let build = Command::new(env!("CARGO_BIN_EXE_zapc"))
        .arg("build")
        .arg(&zap)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("build SIGINT repro");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let result = Command::new(&exe).output().expect("run SIGINT repro");
    assert_eq!(result.status.signal(), Some(2), "{result:?}");
    assert!(result.stdout.is_empty(), "{result:?}");
}

#[cfg(unix)]
#[test]
fn signal_flood_does_not_hang_process_shutdown() {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let zap = dir.join("signal_flood_exit.zap");
    let exe = dir.join("signal_flood_exit");
    std::fs::write(
        &zap,
        r#"import signal
import sys

def main():
    signal.notify(Signal.SIGWINCH)
    sys.write(sys.stdout(), "R")
    input()
"#,
    )
    .expect("write signal shutdown fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_zapc"))
        .arg("build")
        .arg(&zap)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("build signal shutdown fixture");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );

    for round in 0..100 {
        let mut child = Command::new(&exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start signal shutdown fixture");
        let mut stdout = child.stdout.take().expect("readiness pipe");
        let mut stdin = child.stdin.take().expect("release pipe");
        let mut watch = libc::pollfd {
            fd: stdout.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let mut marker = [0];
        // SAFETY: watch is a live pollfd and stdout owns the descriptor.
        if unsafe { libc::poll(&mut watch, 1, 5_000) } != 1
            || stdout.read_exact(&mut marker).is_err()
            || marker != *b"R"
        {
            let _ = child.kill();
            let _ = child.wait();
            panic!("round {round}: signal subscription did not become ready");
        }

        let pid = child.id() as libc::pid_t;
        // Build a backlog before releasing main, and keep sending briefly
        // across teardown. SIGWINCH is ignored under the restored disposition.
        // SAFETY: the direct child remains unreaped while we use its PID.
        for _ in 0..32 {
            unsafe { libc::kill(pid, libc::SIGWINCH) };
        }
        if let Err(error) = stdin.write_all(b"exit\n") {
            let _ = child.kill();
            let _ = child.wait();
            panic!("round {round}: could not release main: {error}");
        }
        drop(stdin);
        for _ in 0..128 {
            unsafe { libc::kill(pid, libc::SIGWINCH) };
        }

        // Stop sending so a lost shutdown wake cannot be rescued by the test.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = child.try_wait().expect("poll fixture exit") {
                assert!(status.success(), "round {round}: {status}");
                break;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("round {round}: process hung while stopping the signal thread");
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
