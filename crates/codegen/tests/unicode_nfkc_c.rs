//! Compiles and runs the standalone C unit test for the NFKC normalization
//! runtime fragment (`unicode_nfkc_test.c`, which `#include`s
//! `runtime/unicode_ucd_tables.inc.c` + `runtime/unicode_nfkc.inc.c`) under
//! ASan+UBSan, so the #1962 confusable-netloc gate and the whole NFKC subsystem
//! are exercised against the official Unicode conformance vectors by the normal
//! `cargo test` run with no LLVM. It needs only a C compiler, so it runs on any
//! CI host — including the laptop CI that cannot build the precise-Immix codegen
//! (local Docker is banned). The harness holds the assertions and the
//! conformance fixture path; this builds it, runs it, and fails if it exits
//! non-zero.

use std::path::PathBuf;
use std::process::Command;

/// A C compiler to use: `$CC` if set, else the first of clang/cc/gcc that runs.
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
fn unicode_nfkc_runtime_c_unit_test() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest.join("tests").join("unicode_nfkc_test.c");
    assert!(src.exists(), "missing C test harness: {}", src.display());
    let fixture = manifest
        .join("tests")
        .join("data")
        .join("nfkc_conformance.txt");
    assert!(
        fixture.exists(),
        "missing conformance fixture: {}",
        fixture.display()
    );

    let Some(cc) = c_compiler() else {
        eprintln!("unicode_nfkc_runtime_c_unit_test: no C compiler found; skipping");
        return;
    };

    let out_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let bin = out_dir.join("unicode_nfkc_test_bin");

    // ASan+UBSan catches any out-of-bounds access in the table binary searches,
    // the decomposition/composition scratch buffers, or the UTF-8 codec. -O1 so
    // the sanitizers see realistic codegen without the setjmp clobber warnings
    // the other harnesses hit (no setjmp here, but we keep the proven flags).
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
    args.push(src.to_str().unwrap());
    args.push("-o");
    args.push(bin.to_str().unwrap());

    let compile = Command::new(&cc)
        .args(&args)
        .output()
        .expect("spawn C compiler for unicode_nfkc runtime tests");
    assert!(
        compile.status.success(),
        "compiling unicode_nfkc_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin)
        .arg(&fixture)
        .output()
        .expect("run unicode_nfkc runtime tests");
    assert!(
        run.status.success(),
        "unicode_nfkc_test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
