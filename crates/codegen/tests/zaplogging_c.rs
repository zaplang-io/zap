//! Drive the C logging runtime independently of LLVM.

#[cfg(unix)]
#[test]
fn logging_runtime_c_unit_test() {
    use std::path::Path;
    use std::process::Command;

    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/zaplogging_test.c");
    let binary = Path::new(env!("CARGO_TARGET_TMPDIR")).join("zaplogging_test");
    let compile = Command::new(compiler)
        .args([
            "-std=c11",
            "-O1",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-pthread",
            "-fsanitize=address,undefined",
        ])
        .arg(source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("spawn C compiler");
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(binary).output().expect("run logging tests");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
