//! Compile and run the native fs.glob path-helper unit tests (#2436) with the
//! host C compiler under AddressSanitizer + UndefinedBehaviorSanitizer.
//!
//! The harness `#include`s the real `os_fs.inc.c` runtime fragment and drives
//! `zap_glob_join`/`zap_glob_split`/`zap_glob_dup` directly. Before the #2436
//! fix, `zap_glob_join` over-reads its heap-allocated parent path and ASan
//! aborts here regardless of heap layout; after the fix the joins are asserted
//! byte-for-byte.
//!
//! Sanitized-harness landmines handled (see memory notes):
//!   * `-O1` so GCC's setjmp/longjmp clobber analysis stays quiet.
//!   * `-Wno-unused-function` because the standalone TU pulls in the whole
//!     fragment, most of whose static helpers this harness never calls.
//!   * `__asan_default_options` => `detect_leaks=0` in the C file so the Linux
//!     LeakSanitizer leg tolerates the never-freed GC-allocator stubs.

use std::path::Path;
use std::process::Command;

#[test]
fn glob_path_helpers_c_unit_test() {
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/zapglob_test.c");
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("zapglob_test{}", std::env::consts::EXE_SUFFIX));
    let compile = Command::new(&compiler)
        .args([
            "-std=c11",
            "-O1",
            "-g",
            "-fno-omit-frame-pointer",
            "-fsanitize=address,undefined",
            "-Wall",
            "-Wextra",
            "-Wno-unused-function",
            "-Wno-unused-variable",
            "-Wno-unused-but-set-variable",
            "-Wno-unused-parameter",
        ])
        .arg(&src)
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("spawn C compiler for glob runtime tests");
    assert!(
        compile.status.success(),
        "compiling zapglob_test.c failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&bin)
        .env("ASAN_OPTIONS", "abort_on_error=1:detect_leaks=0")
        .env("UBSAN_OPTIONS", "halt_on_error=1:abort_on_error=1")
        .output()
        .expect("run glob runtime tests");
    assert!(
        run.status.success(),
        "zapglob_test failed (exit {:?}):\nstdout:\n{}\nstderr:\n{}",
        run.status.code(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
