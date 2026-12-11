//! Compile and run the native signal mapping unit tests with the host C compiler.

use std::path::Path;
use std::process::Command;

#[test]
fn signal_platform_c_unit_test() {
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/zapsignal_platform_test.c");
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "zapsignal_platform_test{}",
        std::env::consts::EXE_SUFFIX
    ));
    let compile = Command::new(compiler)
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(src)
        .arg("-lm")
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("spawn C compiler for signal mapping tests");
    assert!(
        compile.status.success(),
        "compiling zapsignal_platform_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(bin)
        .output()
        .expect("run signal mapping tests");
    assert!(
        run.status.success(),
        "zapsignal_platform_test failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
