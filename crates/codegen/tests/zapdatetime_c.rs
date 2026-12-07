//! Compiles and runs the standalone C unit test for the `datetime` runtime
//! fragment (`zapdatetime_test.c`, which includes `tzdata_generated.inc.c` +
//! `time_datetime.inc.c`), so the formatters, parsers, validators and value
//! conversions are exercised host-side without the LLVM backend — the
//! datetime-parity epic's verification method (#1740). Range validation (#1746)
//! means the public API never feeds a formatter an out-of-range field, so this
//! harness is the walled garden for the memory-safety guarantees of #1741 and
//! for every runtime value the module computes.
//!
//! The harness holds the assertions; this builds it, runs it, and fails if it
//! exits non-zero. AddressSanitizer + UBSan are enabled when the toolchain
//! accepts them (so a reintroduced buffer overflow is caught), falling back to a
//! plain build otherwise.

use std::path::PathBuf;
use std::process::Command;

/// A C compiler to use: `$CC` if set, else the first of cc/clang/gcc that runs.
fn c_compiler() -> Option<String> {
    if let Ok(cc) = std::env::var("CC") {
        if !cc.trim().is_empty() {
            return Some(cc);
        }
    }
    for cand in ["clang", "cc", "gcc"] {
        if Command::new(cand)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Some(cand.to_string());
        }
    }
    None
}

fn try_compile(
    cc: &str,
    src: &PathBuf,
    inc: &PathBuf,
    bin: &PathBuf,
    san: bool,
) -> Result<(), String> {
    let mut cmd = Command::new(cc);
    cmd.args([
        "-std=c11",
        "-O1",
        "-g",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Wno-unused-parameter",
        "-Wno-missing-field-initializers",
    ]);
    if san {
        cmd.args(["-fsanitize=address,undefined", "-fno-omit-frame-pointer"]);
    }
    cmd.arg("-I").arg(inc);
    cmd.arg(src).arg("-o").arg(bin);
    // The #1745 float-timestamp path calls libm (`nearbyint`, …); link it
    // explicitly so the standalone TU resolves on glibc, where neither gcc nor
    // clang links libm implicitly (order-sensitive: after the source). Harmless
    // on macOS, where libm is part of libSystem.
    cmd.args(["-lm", "-pthread"]);
    let out = cmd.output().map_err(|e| format!("spawn {cc}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

#[test]
fn datetime_c_unit_test() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest.join("tests").join("zapdatetime_test.c");
    let inc = manifest.join("src").join("runtime");
    assert!(src.exists(), "missing C test harness: {}", src.display());

    let Some(cc) = c_compiler() else {
        eprintln!("datetime_c_unit_test: no C compiler found; skipping");
        return;
    };

    let out_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let bin = out_dir.join("zapdatetime_test_bin");

    // Prefer a sanitized build (real memory-safety coverage); fall back to a
    // plain build on a toolchain that lacks ASan/UBSan.
    let mut sanitized = true;
    if let Err(e) = try_compile(&cc, &src, &inc, &bin, true) {
        eprintln!("datetime_c_unit_test: sanitized build failed, retrying plain:\n{e}");
        sanitized = false;
        if let Err(e2) = try_compile(&cc, &src, &inc, &bin, false) {
            panic!("compiling zapdatetime_test.c failed:\n{e2}");
        }
    }

    let mut run = Command::new(&bin);
    if sanitized {
        run.env("ASAN_OPTIONS", "detect_leaks=0")
            .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1");
    }
    let run = run.output().expect("failed to run compiled C test");
    print!("{}", String::from_utf8_lossy(&run.stdout));
    assert!(
        run.status.success(),
        "zapdatetime_test reported failures:\n{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
