//! FFI-10 (#550) end-to-end: **live generate → compile → call**, the one golden
//! that needs the LLVM backend (so it is gated on the `codegen` feature and runs
//! only in the LLVM-18 CI lanes, under whichever collector that job builds —
//! gc-immix and gc-boehm in the `full`/`arm64` jobs). Needs `clang` on `PATH`
//! (the CI image ships clang-18; `zap bindgen` uses it to parse the header).
//!
//! It drives the whole FFI-10 pipeline against a real header: `zap bindgen`
//! parses `calc.h` and emits the raw bindings (an `extern "c":` block, an
//! `@repr(c)` struct, a `const` from a `#define`, and a `link: source`
//! directive); those are compiled and the vendored C is **called** through the
//! FFI boundary, passing a `@repr(c)` struct by value and reading a bound const.
//! `calc_add(2,3)=5` + `calc_sum_pair({4,6})=10` + `CALC_BIAS=10` → `25`.
//!
//! The hermetic generation correctness (byte-for-byte output, type-check) is
//! proven without LLVM in `zapc_bindgen`'s tests and `bindgen_550.rs`; this test
//! is specifically the compile-and-call half.
#![cfg(feature = "codegen")]

use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ffi_bindgen")
}

#[test]
fn bindgen_generate_compile_call() {
    let zap = env!("CARGO_BIN_EXE_zap");
    let fx = fixture_dir();

    // A unique scratch project dir holding the vendored C the binding links.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let work = std::env::temp_dir().join(format!("zap_bindgen_e2e_{}_{nanos}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(work.join("csrc")).expect("mkdir work/csrc");
    std::fs::copy(fx.join("csrc/calc.c"), work.join("csrc/calc.c")).expect("copy calc.c");

    // 1) LIVE generate the `-sys` bindings from the header (clang subprocess).
    let gen = Command::new(zap)
        .arg("bindgen")
        .arg(fx.join("calc.h"))
        .args(["--link", "source:csrc/calc.c", "--module", "calc_sys"])
        .output()
        .expect("spawn `zap bindgen`");
    assert!(
        gen.status.success(),
        "`zap bindgen` failed (clang on PATH?): {}",
        String::from_utf8_lossy(&gen.stderr)
    );
    let mut program = String::from_utf8(gen.stdout).expect("utf8 bindings");
    program.push_str(&std::fs::read_to_string(fx.join("main_tail.zap")).expect("read tail"));
    std::fs::write(work.join("prog.zap"), &program).expect("write prog.zap");

    // 2 + 3) compile the generated bindings + vendored C, run, and CALL across
    // the boundary.
    let run = Command::new(zap)
        .arg("run")
        .arg("prog.zap")
        .current_dir(&work)
        .output()
        .expect("spawn `zap run`");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        run.status.success(),
        "`zap run` of the generated binding failed:\n{stderr}"
    );
    assert_eq!(
        stdout.trim(),
        "25",
        "wrong result calling the generated binding:\n{stderr}"
    );

    let _ = std::fs::remove_dir_all(&work);
}
