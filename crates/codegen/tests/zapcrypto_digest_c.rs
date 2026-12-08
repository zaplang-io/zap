//! Run the portable C digest harness. Windows exercises the full runtime via
//! its A4 integration harness, including binary file mode.

#![cfg(unix)]

use std::path::Path;
use std::process::Command;

#[test]
fn crypto_digest_c_unit_test() {
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/zapcrypto_digest_test.c");
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("zapcrypto_digest_test");
    let compile = Command::new(compiler)
        .args([
            "-std=c11",
            "-O1",
            "-Wall",
            "-Wextra",
            "-fsanitize=address,undefined",
            "-fno-omit-frame-pointer",
        ])
        .arg(src)
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("compile crypto digest C tests");
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(bin)
        .output()
        .expect("run crypto digest C tests");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
