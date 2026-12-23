use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn imported_generic_owner_specializes_associated_and_private_method_bodies() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("generic-owner-methods-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("boxes.zap"),
        "\
struct Box[T]:
    T value

    def make(T value) -> Box[T]:
        return Box(value)

    def get(self) -> T:
        return self._helper()

    def _helper(self) -> T:
        return self.value

    def unused(self) -> T:
        return self.value
",
    )
    .unwrap();
    let main = dir.join("main.zap");
    fs::write(
        &main,
        "\
import boxes

def main():
    boxes.Box[int64] box = boxes.Box[int64].make(41)
    print(box.get())
",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_zap"))
        .args(["ir"])
        .arg(&main)
        .output()
        .unwrap();
    let zir = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for method in ["make", "get", "_helper"] {
        assert!(
            zir.contains(&format!("func @__zm1_boxes__Box$int64__{method}(")),
            "{zir}"
        );
    }
    assert!(!zir.contains("func @__zm1_boxes__Box$int64__unused("));
}
