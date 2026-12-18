//! Exercise typed and uncaught codec errors using one native binary per GC.
#![cfg(feature = "codegen")]

use std::fmt::Write;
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
        // CPython's UnicodeDecodeError message (#2523).
        (
            "str(bytes([255]), \"utf-8\")",
            "'utf-8' codec can't decode byte 0xff in position 0: invalid start byte",
        ),
        ("bytes([256])", "bytes(): list element out of range"),
        ("bytes([-1])", "bytes(): list element out of range"),
        (
            r#"base64.b64encode(b"", altchars=b"-")"#,
            "base64: altchars must contain exactly two bytes",
        ),
        (
            r#"base64.b64decode("Zg==", altchars=b"-")"#,
            "base64: altchars must contain exactly two bytes",
        ),
        (
            r#"base64.b64decode("Zm9v!", validate=True)"#,
            "base64: invalid character",
        ),
        (
            r#"base64.standard_b64decode("Zg")"#,
            "base64: incorrect padding",
        ),
        (
            r#"base64.urlsafe_b64decode("-_8")"#,
            "base64: incorrect padding",
        ),
        (r#"base64.decodebytes(b"Zg")"#, "base64: incorrect padding"),
        (
            r#"base64.b16decode("0")"#,
            "base64: odd-length Base16 input",
        ),
        (
            r#"base64.b32decode("MY=====")"#,
            "base64: incorrect Base32 padding",
        ),
        (
            r#"base64.b32decode("MZX=====")"#,
            "base64: incorrect Base32 padding",
        ),
        (
            r#"base64.b32hexdecode("CP?MU===")"#,
            "base64: invalid character",
        ),
        (
            r#"base64.a85decode("!z")"#,
            "base64: Ascii85 shorthand inside a group",
        ),
        (
            r#"base64.a85decode("u")"#,
            "base64: one-character Base85 final group",
        ),
        (
            r#"base64.b85decode("0")"#,
            "base64: one-character Base85 final group",
        ),
        (
            r#"base64.b85decode("~~~~~")"#,
            "base64: Base85 group overflows 32 bits",
        ),
        (
            r#"base64.z85decode(b="0")"#,
            "base64: one-character Base85 final group",
        ),
        (
            "base64.z85decode(\"#####\")",
            "base64: Base85 group overflows 32 bits",
        ),
    ];
    let mut dispatch = String::new();
    for (index, (expression, _)) in cases.iter().enumerate() {
        writeln!(
            dispatch,
            "    if scenario == \"{index}\":\n        print({expression})"
        )
        .unwrap();
    }
    let mut program = format!("def fail(str scenario):\n{dispatch}");
    // Put the codec calls themselves under the typed handler. This exercises
    // the seam's local unwind edge as well as propagation to a caller.
    program.push_str("\ndef catch_value_error(str scenario):\n    try:\n");
    for line in dispatch.lines() {
        writeln!(program, "    {line}").unwrap();
    }
    program.push_str(
        r#"    except ValueError:
        print("ValueError")

def main():
    auto args = sys.argv()
    auto scenario = args[1]
    auto mode = args[2]
    if mode == "typed":
        catch_value_error(scenario)
    elif mode == "parent":
        try:
            fail(scenario)
        except Exception:
            print("Exception")
    else:
        fail(scenario)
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
