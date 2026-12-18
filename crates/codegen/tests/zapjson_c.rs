//! Compiles and runs the standalone C unit test for the `json` runtime tokenizer
//! (`zapjson_test.c`, which `#include`s `runtime/json.inc.c`) under ASan+UBSan,
//! so the #1806 number-token fix — an integer literal of ANY magnitude stays an
//! INT token (no silent widen-to-FLOAT), `zap_json_lex_num` recovers the exact
//! literal text for the `bigint` / `Decimal` DOM path, and non-RFC-8259 input is
//! a catchable reject — is exercised under the normal `cargo test` run with no
//! LLVM. It needs only a C compiler, so it runs on any CI host — including the
//! laptop CI that cannot build the precise-Immix codegen — and is the
//! deterministic tokenizer gate for #1806 (local Docker is banned).
//!
//! The YAML event adapter uses the same C tokenizer harness and sanitizer gate.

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
fn json_runtime_c_unit_test() {
    runtime_contract("zapjson");
}

#[test]
fn yaml_runtime_c_unit_test() {
    runtime_contract("zapyaml");
}

fn runtime_contract(name: &str) {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest.join("tests").join(format!("{name}_test.c"));
    assert!(src.exists(), "missing C test harness: {}", src.display());

    let Some(cc) = c_compiler() else {
        eprintln!("{name} runtime contract: no C compiler found; skipping");
        return;
    };

    let out_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let bin = out_dir.join(format!("{name}_test_bin"));

    // ASan+UBSan: catches any out-of-bounds read of the number-token span, the
    // offset arithmetic in `zap_json_lex_num`, and any UB in the tokenizer.
    let mut args = vec![
        "-std=gnu11",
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
        .expect("failed to spawn C compiler");
    assert!(
        compile.status.success(),
        "compiling {name}_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin)
        .output()
        .expect("failed to run compiled C test");
    print!("{}", String::from_utf8_lossy(&run.stdout));
    assert!(
        run.status.success(),
        "{name}_test reported failures:\n{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
