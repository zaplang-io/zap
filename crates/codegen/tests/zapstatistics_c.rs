//! Compile and run the native statistics kernels with the CI host C compiler.

use std::path::Path;
use std::process::Command;

#[test]
fn statistics_c_unit_test() {
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/zapstatistics_test.c");
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "zapstatistics_test{}",
        std::env::consts::EXE_SUFFIX
    ));
    let compile = Command::new(compiler)
        .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"])
        .arg(src)
        .args(["-lm", "-o"])
        .arg(&bin)
        .output()
        .expect("spawn C compiler for statistics runtime tests");
    assert!(
        compile.status.success(),
        "compiling zapstatistics_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(bin)
        .output()
        .expect("run statistics runtime tests");
    assert!(
        run.status.success(),
        "zapstatistics_test failed:\n{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
