//! Runs the standalone C XML cursor tests under ASan and UBSan.
#![cfg(unix)]

use std::path::Path;
use std::process::Command;

#[test]
fn xml_runtime_c_unit_test() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("zapxml_test");
    let cc = std::env::var_os("CC").unwrap_or_else(|| "cc".into());
    let compile = Command::new(cc)
        .args([
            "-std=c11",
            "-O1",
            "-Werror",
            "-Wall",
            "-Wextra",
            "-fsanitize=address,undefined",
        ])
        .arg(root.join("tests/zapxml_test.c"))
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("start C compiler");
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(bin).output().expect("run C XML tests");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
