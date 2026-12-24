//! End-to-end tests for an executable `build.zap` (FFI-7a-2, #2324).
//!
//! Each test scaffolds a tiny package (a `zap.toml` with a `build` key, a
//! trivial `src/main.zap`, and a `build.zap`), runs the real `zap build`
//! binary, and asserts the outcome. These exercise the whole path the design
//! builds up: the orchestrator discovers the script, runs it in the build worker
//! confined by the #2323 sandbox, parses its `@@ZAPBUILD@@` directives, probes
//! `pkg-config` out-of-sandbox, and folds the result into the link.
//!
//! Linux + codegen only: the sandbox ships Linux-only (#2323) and running a
//! build script compiles and links a real binary (needs the `llvm` feature and a
//! C toolchain). The filesystem-confinement test additionally needs Landlock and
//! skips without it (the authoritative run is the zap-ci box / codegen CI leg).
#![cfg(all(target_os = "linux", feature = "codegen"))]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn zap() -> Command {
    Command::new(env!("CARGO_BIN_EXE_zap"))
}

/// A fresh, unique scratch directory under the test target dir.
fn scratch(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("buildzap-{tag}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    base
}

/// Scaffold a package in a fresh dir: `zap.toml` (with the given `build` value,
/// or none), `src/main.zap` printing `marker`, and `build.zap` with `script`.
/// Returns (package_dir, entry_path).
fn make_pkg(tag: &str, build_key: Option<&str>, script: &str, marker: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(tag);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let build_line = match build_key {
        Some(b) => format!("build = \"{b}\"\n"),
        None => String::new(),
    };
    std::fs::write(
        dir.join("zap.toml"),
        format!("[package]\nname = \"t\"\nversion = \"0.1.0\"\n{build_line}"),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.zap"),
        format!("def main():\n    print({marker:?})\n"),
    )
    .unwrap();
    std::fs::write(dir.join("build.zap"), script).unwrap();
    let entry = dir.join("src/main.zap");
    (dir, entry)
}

/// Run `zap build <entry> -o <dir>/app` and return (success, combined output,
/// the binary path).
fn build(dir: &Path, entry: &Path) -> (bool, String, PathBuf) {
    let exe = dir.join("app");
    let out = zap()
        .arg("build")
        .arg(entry)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("spawn zap build");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), combined, exe)
}

/// True iff the sandbox's Landlock filesystem layer can be enforced here (the
/// fail-closed filesystem test needs it).
fn landlock_ready() -> bool {
    zapc::sandbox::available().landlock
}

#[test]
fn build_script_links_generates_and_runs() {
    // The script declares a system lib, a compile flag, and a generated C source;
    // the build must succeed, the binary must run, and the generated C must have
    // been written into the package's build output dir.
    let script = "import buildkit\n\
         def build(buildkit.BuildCtx ctx):\n\
         \x20   ctx.link_system(\"m\")\n\
         \x20   ctx.add_cflag(\"-DFROM_BUILD=1\")\n\
         \x20   ctx.generated_source(\"gen.c\", \"int zap_build_marker(void){return 7;}\\n\")\n";
    let (dir, entry) = make_pkg("ok", Some("build.zap"), script, "hello-build");
    let (ok, out, exe) = build(&dir, &entry);
    assert!(ok, "build failed:\n{out}");
    assert!(exe.is_file(), "no binary produced:\n{out}");
    assert!(
        dir.join(".zap-build/out/gen.c").is_file(),
        "generated C was not written"
    );
    let run = Command::new(&exe).output().expect("run built binary");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "hello-build");
}

#[test]
fn build_script_error_fails_cleanly_with_no_binary() {
    let script = "import buildkit\n\
         def build(buildkit.BuildCtx ctx):\n\
         \x20   raise \"deliberate build failure\"\n";
    let (dir, entry) = make_pkg("err", Some("build.zap"), script, "x");
    let (ok, out, exe) = build(&dir, &entry);
    assert!(!ok, "build unexpectedly succeeded:\n{out}");
    assert!(
        out.contains("deliberate build failure"),
        "missing the script's error message:\n{out}"
    );
    assert!(!exe.is_file(), "a binary was produced despite the failure");
}

#[test]
fn build_script_type_error_names_build_zap_with_its_location() {
    // #2610: a front-end error in the script used to name the deleted
    // `.zapbuild-harness-<pid>.zap` with no location.
    let script = "import buildkit\n\
         def build(buildkit.BuildCtx ctx):\n\
         \x20   int64 x = \"nope\"\n";
    let (dir, entry) = make_pkg("typeerr", Some("build.zap"), script, "x");
    let (ok, out, exe) = build(&dir, &entry);
    assert!(!ok, "build unexpectedly succeeded:\n{out}");
    assert!(out.contains("build.zap:3:"), "no script location:\n{out}");
    assert!(out.contains(": error[ZAP"), "no diagnostic code:\n{out}");
    assert!(
        out.contains("    int64 x = \"nope\"\n"),
        "no source line:\n{out}"
    );
    assert!(
        !out.contains(".zapbuild-harness"),
        "names the temp harness:\n{out}"
    );
    assert!(!exe.is_file());
}

#[test]
fn build_script_lowering_error_keeps_its_code_and_location() {
    // #2608: a script that type-checks but fails in lowering used to print
    // `compiling the build script failed: <message>` with no code.
    let script = "import buildkit\n\
         def depth[T](T value, int64 n) -> int64:\n\
         \x20   if n == 0:\n\
         \x20       return 0\n\
         \x20   return 1 + depth[list[T]]([value], n - 1)\n\
         \n\
         def build(buildkit.BuildCtx ctx):\n\
         \x20   print(depth[int64](1, 3))\n";
    let (dir, entry) = make_pkg("lowerr", Some("build.zap"), script, "x");
    let (ok, out, exe) = build(&dir, &entry);
    assert!(!ok, "build unexpectedly succeeded:\n{out}");
    assert!(
        out.contains("build.zap:2:1: error[ZAP6001]: generic specialization limit exceeded"),
        "missing the coded, located diagnostic:\n{out}"
    );
    assert!(
        !out.contains("compiling the build script failed"),
        "reported as a backend failure:\n{out}"
    );
    assert!(!exe.is_file());
}

#[test]
fn build_script_cannot_write_outside_the_output_dir() {
    if !landlock_ready() {
        eprintln!("skip build_script_cannot_write_outside_the_output_dir: Landlock unavailable");
        return;
    }
    // The escape target is a sibling of the package, outside the one writable
    // output dir. The sandbox must deny the write; the script's `fs.write_file`
    // raises a catchable permission error the harness reports as a clean failure,
    // and the file must not exist.
    let escape = scratch("escape-target").join("escaped.txt");
    let _ = std::fs::remove_file(&escape);
    let script = format!(
        "import buildkit\n\
         import fs\n\
         def build(buildkit.BuildCtx ctx):\n\
         \x20   fs.write_file({:?}, \"escaped\")\n",
        escape.to_string_lossy()
    );
    let (dir, entry) = make_pkg("escape", Some("build.zap"), &script, "x");
    let (ok, out, exe) = build(&dir, &entry);
    assert!(!ok, "build unexpectedly succeeded:\n{out}");
    assert!(
        !escape.is_file(),
        "the sandbox did NOT prevent the out-of-policy write"
    );
    assert!(
        out.to_lowercase().contains("permission denied") || out.contains("build script"),
        "expected a denied-write failure:\n{out}"
    );
    assert!(!exe.is_file());
}

#[test]
fn dependency_build_script_is_refused() {
    // A materialized dependency that declares its own `build` key must fail the
    // build, citing the #2325 trust model — first-party scripts only for now.
    let script = "import buildkit\n\
         def build(buildkit.BuildCtx ctx):\n\
         \x20   ctx.link_system(\"m\")\n";
    let (dir, entry) = make_pkg("dep", Some("build.zap"), script, "x");
    let dep = dir.join("zenv/pkg/baddep");
    std::fs::create_dir_all(&dep).unwrap();
    std::fs::write(
        dep.join("zap.toml"),
        "[package]\nname = \"baddep\"\nversion = \"0.1.0\"\nbuild = \"build.zap\"\n",
    )
    .unwrap();
    let (ok, out, exe) = build(&dir, &entry);
    assert!(!ok, "build unexpectedly succeeded:\n{out}");
    assert!(out.contains("2325"), "missing the #2325 citation:\n{out}");
    assert!(
        out.contains("baddep"),
        "missing the dependency name:\n{out}"
    );
    assert!(!exe.is_file());
}

#[test]
fn missing_build_script_is_a_clear_error() {
    // `build` names a script that does not exist on disk.
    let (dir, entry) = make_pkg("missing", Some("nope.zap"), "", "x");
    std::fs::remove_file(dir.join("build.zap")).ok();
    // Point the key at a file we never create.
    std::fs::write(
        dir.join("zap.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\nbuild = \"nope.zap\"\n",
    )
    .unwrap();
    let (ok, out, exe) = build(&dir, &entry);
    assert!(!ok, "build unexpectedly succeeded:\n{out}");
    assert!(
        out.contains("does not exist") || out.contains("nope.zap"),
        "expected a missing-script error:\n{out}"
    );
    assert!(!exe.is_file());
}

#[test]
fn no_build_key_builds_without_orchestration() {
    // A package with no `build` key compiles and runs as an ordinary program —
    // the orchestrator is a no-op.
    let (dir, entry) = make_pkg("plain", None, "", "plain-ok");
    let (ok, out, exe) = build(&dir, &entry);
    assert!(ok, "plain build failed:\n{out}");
    let run = Command::new(&exe).output().expect("run");
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "plain-ok");
}
