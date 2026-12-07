//! Exercise typed and uncaught codec errors using one native binary per GC.
#![cfg(feature = "codegen")]

use std::path::Path;
use std::process::Command;

#[test]
fn codec_input_errors_are_value_errors() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let source = dir.join("codec_errors.zap");
    let exe = dir.join(format!("codec_errors_bin{}", std::env::consts::EXE_SUFFIX));
    let cases = [
        ("base64.decode(\"Zm9v!\")", "base64: invalid character"),
        (
            "base64.urlsafe_decode(\"Zm9v!\")",
            "base64: invalid character",
        ),
        (
            "crypto.b64url_decode(\"Zm9v!\")",
            "base64: invalid character",
        ),
        ("hex.decode(\"a\")", "hex.decode: odd-length hex string"),
        ("hex.decode(\"zz\")", "hex.decode: invalid hex digit"),
        ("crypto.unhex(\"a\")", "hex.decode: odd-length hex string"),
        ("crypto.unhex(\"zz\")", "hex.decode: invalid hex digit"),
        ("str(bytes([255]), \"utf-8\")", "invalid UTF-8"),
        ("bytes([256])", "bytes(): list element out of range"),
        ("bytes([-1])", "bytes(): list element out of range"),
    ];
    let mut program = String::from("def fail(str case):\n");
    for (index, (expression, _)) in cases.iter().enumerate() {
        program.push_str(&format!(
            "    if case == \"{index}\":\n        print({expression})\n"
        ));
    }
    program.push_str(
        r#"
def main():
    auto args = sys.argv()
    auto case = args[1]
    auto mode = args[2]
    if mode == "typed":
        try:
            fail(case)
        except ValueError:
            print("ValueError")
    elif mode == "parent":
        try:
            fail(case)
        except Exception:
            print("Exception")
    else:
        fail(case)
"#,
    );
    std::fs::write(&source, program).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_zap"))
        .arg("build")
        .arg(source)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("build codec error tests");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );

    for (index, (expression, message)) in cases.iter().enumerate() {
        for (mode, caught_by) in [("typed", "ValueError"), ("parent", "Exception")] {
            let result = Command::new(&exe)
                .args([index.to_string().as_str(), mode])
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert_eq!(
                result.status.code(),
                Some(0),
                "{expression} ({mode}): {stderr}"
            );
            assert_eq!(
                String::from_utf8_lossy(&result.stdout).trim_end(),
                caught_by,
                "{expression}"
            );
        }
        let result = Command::new(&exe)
            .args([index.to_string().as_str(), "uncaught"])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(1), "{expression}: {stderr}");
        assert!(
            stderr.contains("Uncaught exception:") && stderr.contains(message),
            "{expression}: {stderr}"
        );
    }
}
