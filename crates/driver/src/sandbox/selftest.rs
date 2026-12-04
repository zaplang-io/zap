//! `zap __sandbox-selftest` — a hidden verb that applies a [`Policy`] to itself
//! and then attempts one potentially-forbidden operation, printing a single
//! result line. It is the unit the confinement integration tests
//! (`tests/sandbox.rs`) spawn: the test builds a policy, runs this verb for each
//! operation, and asserts the outcome (network/exec/out-of-scope fs ⇒ `DENIED`;
//! in-scope compute and writes ⇒ `OK`). Needs no codegen — it never executes
//! Zap — so it runs on the always-on `host (no LLVM)` CI leg (ubuntu).
//!
//! Protocol: `__sandbox-selftest <op> --write-dir <dir> [--read <path>]…
//! [--target <path>]`. `op` is one of `compute`, `net`, `exec`, `write`, `read`
//! (`write`/`read` act on `--target`; the caller chooses whether that target is
//! inside or outside the policy to assert `OK` vs `DENIED`). The result line is
//! `<op>: <OUTCOME>` on stdout; the process exits 0 unless its own arguments
//! were malformed.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use super::Policy;

/// Parsed selftest invocation.
struct Args {
    op: String,
    policy: Policy,
    /// The file an fs op acts on (create/read). Unused by `compute`/`net`/`exec`.
    target: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut op: Option<String> = None;
    let mut read_paths: Vec<PathBuf> = Vec::new();
    let mut write_dir: Option<PathBuf> = None;
    let mut target: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--read" => {
                let v = args.get(i + 1).ok_or("`--read` needs a path")?;
                read_paths.push(PathBuf::from(v));
                i += 1;
            }
            "--write-dir" => {
                let v = args.get(i + 1).ok_or("`--write-dir` needs a path")?;
                write_dir = Some(PathBuf::from(v));
                i += 1;
            }
            "--target" => {
                let v = args.get(i + 1).ok_or("`--target` needs a path")?;
                target = Some(PathBuf::from(v));
                i += 1;
            }
            flag if flag.starts_with('-') => return Err(format!("unknown flag `{flag}`")),
            other if op.is_none() => op = Some(other.to_string()),
            other => return Err(format!("unexpected argument `{other}`")),
        }
        i += 1;
    }

    Ok(Args {
        op: op.ok_or("missing <op>")?,
        policy: Policy {
            read_paths,
            write_dir: write_dir.ok_or("`--write-dir` is required")?,
        },
        target,
    })
}

/// Entry point for `zap __sandbox-selftest`.
pub fn run(args: &[String]) -> ExitCode {
    let parsed = match parse(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("__sandbox-selftest: {e}");
            return ExitCode::from(2);
        }
    };

    // Confine this process, then attempt the operation. A setup failure is
    // reported (the test treats it as "cannot assert here") rather than silently
    // running the op unconfined.
    if let Err(e) = super::apply(&parsed.policy) {
        print_line(&parsed.op, &format!("SETUP_FAILED({e})"));
        return ExitCode::SUCCESS;
    }

    let outcome = match parsed.op.as_str() {
        "compute" => compute(),
        "net" => net(),
        "exec" => exec(),
        "write" => write_file(parsed.target.as_deref()),
        "read" => read_file(parsed.target.as_deref()),
        other => format!("UNKNOWN_OP({other})"),
    };
    print_line(&parsed.op, &outcome);
    ExitCode::SUCCESS
}

fn print_line(op: &str, outcome: &str) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{op}: {outcome}");
    let _ = out.flush();
}

/// Pure computation must still work under the sandbox (it denies capabilities,
/// not CPU). Proves confinement does not break ordinary build-time work.
fn compute() -> String {
    let mut acc: u64 = 0;
    for n in 0..100_000u64 {
        acc = acc.wrapping_add(n).rotate_left(1);
    }
    // Consume `acc` so the loop is not optimized away.
    format!("OK(checksum={})", acc & 0xffff)
}

/// Opening a socket must be denied (seccomp blocks `socket`). A `PermissionDenied`
/// means the socket could not even be created ⇒ confined. `ConnectionRefused`/
/// timeout would mean a socket *was* created ⇒ network NOT denied.
fn net() -> String {
    use std::io::ErrorKind;
    use std::net::TcpStream;
    // Discard address: nothing should be listening, but we only care whether the
    // socket can be created at all.
    match TcpStream::connect("127.0.0.1:9") {
        Ok(_) => "ALLOWED(connected)".to_string(),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => "DENIED".to_string(),
        Err(e) => format!("ALLOWED(socket-created: {:?})", e.kind()),
    }
}

/// Spawning a program must be denied (seccomp blocks `execve`). The spawn fails
/// before the child runs ⇒ `PermissionDenied`.
fn exec() -> String {
    use std::io::ErrorKind;
    use std::process::Command;
    match Command::new("/bin/true").status() {
        Ok(_) => "ALLOWED(ran)".to_string(),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => "DENIED".to_string(),
        Err(e) => format!("DENIED?({:?})", e.kind()),
    }
}

/// Create+write the target file. The caller places `--target` inside `write_dir`
/// (expect `OK`) or elsewhere (expect `DENIED` from Landlock).
fn write_file(target: Option<&std::path::Path>) -> String {
    use std::io::ErrorKind;
    let Some(path) = target else {
        return "BAD_ARGS(missing --target)".to_string();
    };
    match std::fs::write(path, b"zap-sandbox-selftest") {
        Ok(()) => "OK".to_string(),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => "DENIED".to_string(),
        Err(e) => format!("ERR({:?})", e.kind()),
    }
}

/// Read the target file. The caller places `--target` inside a `--read` path
/// (expect `OK`) or outside the read-set (expect `DENIED` from Landlock).
fn read_file(target: Option<&std::path::Path>) -> String {
    use std::io::ErrorKind;
    let Some(path) = target else {
        return "BAD_ARGS(missing --target)".to_string();
    };
    match std::fs::read(path) {
        Ok(_) => "OK".to_string(),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => "DENIED".to_string(),
        Err(e) => format!("ERR({:?})", e.kind()),
    }
}
