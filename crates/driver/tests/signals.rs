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

#[cfg(target_os = "linux")]
#[test]
fn scope_restores_sigterm_on_all_exit_paths() {
    use std::os::unix::process::ExitStatusExt;

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let bin = env!("CARGO_BIN_EXE_zapc");
    let scopes = [
        ("normal", "    scope(cancel_on=[Signal.SIGTERM]):\n        pass\n"),
        (
            "exception",
            "    try:\n        scope(cancel_on=[Signal.SIGTERM]):\n            raise ValueError(\"leave\")\n    except ValueError:\n        pass\n",
        ),
        (
            "timeout",
            "    try:\n        scope(cancel_on=[Signal.SIGTERM], timeout=10):\n            time.sleep_for(time.seconds(30))\n    except ScopeTimeout:\n        pass\n",
        ),
        (
            "nested",
            "    scope(cancel_on=[Signal.SIGTERM]):\n        scope(cancel_on=[Signal.SIGTERM]):\n            pass\n        __raise_signal(15)\n        __signal_drain()\n    sys.write(sys.stderr(), \"outer subscription handled the first signal\")\n",
        ),
    ];
    for (name, scope) in scopes {
        let zap = dir.join(format!("restore_sigterm_{name}.zap"));
        let exe = dir.join(format!("restore_sigterm_{name}"));
        std::fs::write(
            &zap,
            format!(
                "import time\nimport sys\n\ndef main():\n{scope}    __raise_signal(15)\n    __signal_drain()\n"
            ),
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
        if name == "nested" {
            assert_eq!(
                output.stderr,
                b"outer subscription handled the first signal\n"
            );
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
