//! Compile both halves of the PocketFFT runtime seam with ASan and UBSan in CI.

use std::path::Path;
use std::process::Command;

fn run(command: &mut Command) {
    let output = command.output().expect("run FFT test command");
    assert!(
        output.status.success(),
        "{command:?}:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn fft_c_runtime() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let backend = tmp.join("fft_backend.o");
    let runtime = tmp.join("fft_runtime.o");
    let bin = tmp.join(format!("zapfft_test{}", std::env::consts::EXE_SUFFIX));
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let cxx = std::env::var("CXX").unwrap_or_else(|_| "c++".into());
    let sanitize = if cfg!(windows) {
        &[][..]
    } else {
        &[
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=all",
            "-fno-omit-frame-pointer",
        ][..]
    };

    run(Command::new(&cc)
        .args([
            "-std=c11",
            "-O1",
            "-g",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-DZAP_HAVE_FFT",
        ])
        .args(sanitize)
        .arg("-c")
        .arg(root.join("tests/zapfft_test.c"))
        .arg("-o")
        .arg(&runtime));
    run(Command::new(&cxx)
        .args(["-std=c++17", "-O1", "-g", "-fexceptions"])
        .args(sanitize)
        .arg("-I")
        .arg(root.join("../../third_party/pocketfft"))
        .arg("-c")
        .arg(root.join("src/zapfft.cpp"))
        .arg("-o")
        .arg(&backend));
    run(Command::new(cxx)
        .args(sanitize)
        .args([&runtime, &backend])
        .arg("-o")
        .arg(&bin));
    run(Command::new(bin).env("ASAN_OPTIONS", "abort_on_error=1"));
}
