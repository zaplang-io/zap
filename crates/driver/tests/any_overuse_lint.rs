//! End-to-end driver tests for the `Any`-overuse lint (ZAP5141) and its
//! `@dynamic` opt-out (#1729, ADR `decisions/lang/1724-any-type.md`).
//!
//! These drive the real `zap` binary through the host-safe `ir` subcommand (no
//! LLVM needed), so they exercise the whole front-end pipeline: the sema lint,
//! the driver's warning rendering, per-site `# noqa` suppression, the
//! promotion of warnings to a fatal exit under `--warnings-as-errors`, and the
//! `zap explain ZAP5141` registry surface. The lint itself (every fires/silent
//! case) is unit-tested in `zapc_sema::tests::any_overuse_1729`; this file pins
//! the *policy wiring* a team's CI depends on, mirroring `sharing_lint.rs`
//! (ZAP5125).

use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// A process-unique temp path for one fixture's `.zap` source.
fn unique_zap_path() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "zap-anyoveruse-{}-{nanos}-{seq}.zap",
        std::process::id()
    ))
}

/// Run `zap ir [flags] <file>` on `src`, returning the process output. `ir` is
/// host-safe (front-end + lowering only), so this runs on the no-LLVM CI leg.
fn run_ir(src: &str, flags: &[&str]) -> Output {
    let path = unique_zap_path();
    std::fs::write(&path, src).expect("write temp source");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zap"));
    cmd.arg("ir");
    for f in flags {
        cmd.arg(f);
    }
    cmd.arg(&path);
    let out = cmd.output().expect("spawn zap");
    let _ = std::fs::remove_file(&path);
    out
}

fn code(out: &Output) -> i32 {
    out.status.code().expect("process exited with a code")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// A function taking a bare `Any` where a type parameter would serve: the lint
/// fires (a warning on stderr), but the build still succeeds — the program is
/// legal, `Any` is a legal type.
const OVERUSE: &str = "def first(list[Any] xs) -> Any:\n    return xs[0]\ndef main():\n    pass\n";

/// The same boundary, opted out with `@dynamic` on the declaration: no warning.
const OPTED_OUT: &str =
    "@dynamic\ndef first(list[Any] xs) -> Any:\n    return xs[0]\ndef main():\n    pass\n";

#[test]
fn lint_warns_but_build_succeeds_by_default() {
    let out = run_ir(OVERUSE, &[]);
    assert_eq!(
        code(&out),
        0,
        "default build must succeed: {}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("ZAP5141"),
        "expected the Any-overuse warning on stderr, got: {}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("warning"),
        "the diagnostic must render at warning severity, got: {}",
        stderr(&out)
    );
}

#[test]
fn warnings_as_errors_makes_the_lint_fatal() {
    // `--warnings-as-errors` promotes the advisory to a build failure; the
    // `-Werror` alias does the same.
    let out = run_ir(OVERUSE, &["--warnings-as-errors"]);
    assert_eq!(
        code(&out),
        1,
        "warnings-as-errors must fail the build; stderr: {}",
        stderr(&out)
    );
    assert!(stderr(&out).contains("ZAP5141"));

    let out = run_ir(OVERUSE, &["-Werror"]);
    assert_eq!(code(&out), 1, "the -Werror alias must also fail the build");
}

#[test]
fn dynamic_opt_out_silences_the_lint_even_under_werror() {
    // `@dynamic` marks a genuine dynamic boundary, so there is nothing to
    // promote and the build passes even under `--warnings-as-errors`.
    let out = run_ir(OPTED_OUT, &["--warnings-as-errors"]);
    assert_eq!(
        code(&out),
        0,
        "a @dynamic boundary must not warn, so -Werror must pass; stderr: {}",
        stderr(&out)
    );
    assert!(!stderr(&out).contains("ZAP5141"));
}

#[test]
fn noqa_suppression_silences_the_site_even_under_werror() {
    // A `# noqa` on the signature line suppresses the warning entirely, so even
    // `--warnings-as-errors` sees nothing to promote and the build passes.
    let src = "def first(Any x):  # noqa\n    pass\ndef main():\n    pass\n";
    let out = run_ir(src, &["--warnings-as-errors"]);
    assert_eq!(
        code(&out),
        0,
        "a suppressed site must leave nothing for -Werror to fail on; stderr: {}",
        stderr(&out)
    );
    assert!(!stderr(&out).contains("ZAP5141"));
}

#[test]
fn a_generic_signature_raises_no_lint() {
    // The recommended alternative compiles clean under -Werror: a type parameter
    // erases nothing.
    let src = "def first[T](list[T] xs) -> T:\n    return xs[0]\ndef main():\n    pass\n";
    let out = run_ir(src, &["--warnings-as-errors"]);
    assert_eq!(
        code(&out),
        0,
        "a generic signature must not warn; stderr: {}",
        stderr(&out)
    );
    assert!(!stderr(&out).contains("ZAP5141"));
}

#[test]
fn zap_explain_documents_the_code() {
    // The stable `zap explain ZAP5141` surface an agent keys off: the code, its
    // semantic category, and an explanation naming the `@dynamic` opt-out.
    let out = Command::new(env!("CARGO_BIN_EXE_zap"))
        .args(["explain", "ZAP5141"])
        .output()
        .expect("spawn zap explain");
    assert_eq!(code(&out), 0, "zap explain ZAP5141 must succeed");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("ZAP5141"),
        "explain must echo the code, got: {stdout}"
    );
    assert!(
        stdout.contains("semantic"),
        "ZAP5141 is a semantic-category code, got: {stdout}"
    );
    assert!(
        stdout.contains("@dynamic"),
        "explain must name the @dynamic opt-out, got: {stdout}"
    );
}
