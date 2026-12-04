//! Compiles and runs the standalone C unit test for the `uuid` runtime
//! (`zapuuid_test.c`, which `#include`s `runtime/uuid.inc.c`) under ASan+UBSan.
//! This is the memory-safety gate for the Python-parity epic #1958 — above all
//! #1953: every accessor that reads the 16 raw bytes first confirms the backing
//! `bytes` is exactly 16 long, so a short / over-long value raises rather than
//! reading past its allocation (the issue's AddressSanitizer out-of-bounds
//! read). The harness passes short/long `ZapStr`s whose ASan red zone sits right
//! after their `len` bytes, so a missing guard would be a heap-buffer-overflow
//! ASan traps. It also exercises the constructors, accessors, parse and the
//! generators (#1954/#1955/#1956/#1957) for shape and stamping.
//!
//! It needs only a C compiler (no LLVM), so it runs on any CI host — including
//! the laptop CI that cannot build the precise-Immix codegen (local Docker is
//! banned). The harness holds the assertions; this builds it, runs it, and fails
//! if it exits non-zero.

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
fn uuid_runtime_c_unit_test() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest.join("tests").join("zapuuid_test.c");
    assert!(src.exists(), "missing C test harness: {}", src.display());

    let Some(cc) = c_compiler() else {
        eprintln!("uuid_runtime_c_unit_test: no C compiler found; skipping");
        return;
    };

    let out_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let bin = out_dir.join("zapuuid_test_bin");

    // ASan+UBSan: catches any out-of-bounds read in the accessors (the #1953
    // guard) and any UB the field/parse/constructor kernels might introduce.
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
        "-fno-omit-frame-pointer",
    ];
    args.push(src.to_str().unwrap());
    args.push("-lpthread");
    args.push("-o");
    args.push(bin.to_str().unwrap());

    let compile = Command::new(&cc)
        .args(&args)
        .output()
        .expect("failed to spawn C compiler");
    assert!(
        compile.status.success(),
        "compiling zapuuid_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin)
        .output()
        .expect("failed to run compiled C test");
    print!("{}", String::from_utf8_lossy(&run.stdout));
    assert!(
        run.status.success(),
        "zapuuid_test reported failures:\n{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
