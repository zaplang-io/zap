//! Compiles and runs the standalone C unit test for the `math` runtime
//! (`zapmath_test.c`, which `#include`s `runtime/math_random.inc.c`) under
//! ASan+UBSan, so the #1769 parity fixes — fsum / dist / sumprod / isclose
//! numerics (#1772), the scalar domain/range raising paths (#1773), the
//! integer-math overflow / checked-narrowing fixes (#1771), and the new
//! classification helpers (#1775) — are exercised under the normal `cargo test`
//! run with no LLVM. It needs only a C compiler, so it runs on any CI host —
//! including the laptop CI that cannot build the precise-Immix codegen — and is
//! the deterministic numeric gate for the epic (local Docker is banned).
//!
//! The harness holds the assertions; this builds it, runs it, and fails if it
//! exits non-zero.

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

#[test]
fn math_runtime_c_unit_test() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest.join("tests").join("zapmath_test.c");
    assert!(src.exists(), "missing C test harness: {}", src.display());

    let Some(cc) = c_compiler() else {
        eprintln!("math_runtime_c_unit_test: no C compiler found; skipping");
        return;
    };

    let out_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let bin = out_dir.join("zapmath_test_bin");

    // ASan+UBSan: catches out-of-bounds partial-array growth in fsum, the
    // bit-cast union reads, and any UB the numeric kernels might introduce.
    let mut args = vec![
        "-std=c11",
        "-O1",
        "-g",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Wno-unused-parameter",
        "-Wno-missing-field-initializers",
        "-fsanitize=address,undefined",
    ];
    // A couple of hosts' default `cc` is a GCC that needs the sanitizer runtime
    // linked explicitly; clang finds it automatically. Keep the invocation
    // simple and let the compiler driver resolve -fsanitize at link time.
    args.push(src.to_str().unwrap());
    args.push("-lm");
    args.push("-lpthread");
    args.push("-o");
    args.push(bin.to_str().unwrap());

    let compile = Command::new(&cc)
        .args(&args)
        .output()
        .expect("failed to spawn C compiler");
    assert!(
        compile.status.success(),
        "compiling zapmath_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin)
        .output()
        .expect("failed to run compiled C test");
    print!("{}", String::from_utf8_lossy(&run.stdout));
    assert!(
        run.status.success(),
        "zapmath_test reported failures:\n{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
