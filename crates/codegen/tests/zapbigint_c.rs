//! Compiles and runs the standalone C unit test for the bigint <-> unsigned
//! integer runtime conversions (`zapbigint_test.c`) under ASan+UBSan, so the
//! zaplang-io/zap#2283 numeric fixes — `zap_bigint_from_u64` (zero-extend an
//! unsigned source) and `zap_bigint_to_u64` (low-64-bit value in [0, 2^64),
//! raising OverflowError outside it) — are exercised under the normal
//! `cargo test` run with no LLVM. It needs only a C compiler, so it runs on any
//! CI host — including the laptop CI that cannot build the precise-Immix
//! codegen — and is the deterministic host-side numeric gate for #2283 (the
//! behavioural gate is tests/golden/bigint_unsigned_conv.zap on the codegen
//! matrix; local Docker is banned).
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
fn bigint_unsigned_runtime_c_unit_test() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest.join("tests").join("zapbigint_test.c");
    assert!(src.exists(), "missing C test harness: {}", src.display());

    let Some(cc) = c_compiler() else {
        eprintln!("bigint_unsigned_runtime_c_unit_test: no C compiler found; skipping");
        return;
    };

    let out_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let bin = out_dir.join("zapbigint_test_bin");

    // ASan+UBSan: catches any out-of-bounds limb access or UB in the limb/shift
    // arithmetic of the conversion kernels.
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
    args.push("-o");
    args.push(bin.to_str().unwrap());
    // `zap_bigint_to_f64` uses `ldexp`, which glibc keeps in libm.
    args.push("-lm");

    let compile = Command::new(&cc)
        .args(&args)
        .output()
        .expect("failed to spawn C compiler");
    assert!(
        compile.status.success(),
        "compiling zapbigint_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin)
        .output()
        .expect("failed to run compiled C test");
    print!("{}", String::from_utf8_lossy(&run.stdout));
    assert!(
        run.status.success(),
        "zapbigint_test reported failures:\n{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
