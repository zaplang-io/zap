//! Exercise gzip and zlib against the same C library as the runtime.

use std::path::Path;
use std::process::Command;

#[test]
fn gzip_c_unit_test() {
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/zapgzip_test.c");
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("zapgzip_test{}", std::env::consts::EXE_SUFFIX));
    let output = Command::new(compiler)
        .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"])
        .arg(src)
        .arg("-lz")
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("compile gzip runtime tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new(bin).output().expect("run gzip runtime tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
