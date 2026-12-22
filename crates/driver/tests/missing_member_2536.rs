use std::path::PathBuf;
use std::process::Command;

#[test]
fn frontend_prints_a_caret_on_missing_members() {
    let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("missing_member_2536.zap");
    std::fs::write(
        &file,
        "struct Box:\n    int64 x\n\ndef main():\n    auto b = Box(x=1)\n    print(b.missing())\n",
    )
    .unwrap();
    let commands = if cfg!(feature = "codegen") {
        &["ir", "build"][..]
    } else {
        &["ir"][..]
    };
    for command in commands {
        let output = Command::new(env!("CARGO_BIN_EXE_zap"))
            .arg(command)
            .arg(&file)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{command} unexpectedly succeeded");
        assert!(stderr.contains("ZAP4065"), "{stderr}");
        assert!(
            stderr.contains("Box") && stderr.contains("missing"),
            "{stderr}"
        );
        assert!(
            stderr.contains("print(b.missing())") && stderr.contains('^'),
            "{stderr}"
        );
    }
}
