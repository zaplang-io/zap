//! Compile and run the native base64 codec unit tests with the host C compiler.

use std::path::Path;
use std::process::Command;

#[test]
fn base64_c_unit_test() {
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/zapbase64_test.c");
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("zapbase64_test{}", std::env::consts::EXE_SUFFIX));
    let compile = Command::new(compiler)
        .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"])
        .arg(src)
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("spawn C compiler for base64 runtime tests");
    assert!(
        compile.status.success(),
        "compiling zapbase64_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(bin)
        .output()
        .expect("run base64 runtime tests");
    assert!(
        run.status.success(),
        "zapbase64_test failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
