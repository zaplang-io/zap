//! Compile and run the native random runtime unit tests with the host C compiler.

use std::path::Path;
use std::process::Command;

#[test]
fn random_c_unit_test() {
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/zaprandom_test.c");
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("zaprandom_test{}", std::env::consts::EXE_SUFFIX));
    let compile = Command::new(compiler)
        .args([
            "-std=c11",
            "-O1",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-fsanitize=undefined",
            "-fno-sanitize-recover=undefined",
        ])
        .arg(src)
        .args(["-lm", "-pthread"])
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("spawn C compiler for random runtime tests");
    assert!(
        compile.status.success(),
        "compiling zaprandom_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(bin)
        .output()
        .expect("run random runtime tests");
    assert!(
        run.status.success(),
        "zaprandom_test failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
