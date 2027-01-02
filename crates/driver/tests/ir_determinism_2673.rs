//! `zap ir` is byte-identical across process runs (zaplang-io/zap#2673).
//!
//! Each `zap ir` process seeds std `HashMap`s with fresh random keys, so a
//! hash-ordered iteration anywhere on the front-end -> mono -> lowering ->
//! print path shows up as two runs of the same binary printing different ZIR.
//! The capability-table PRs (#2645) verify refactors by diffing `zap ir` over
//! the corpus; this test keeps that check meaningful.
//!
//! Host-safe: runs the no-LLVM `zap` binary, never codegen.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Process runs per program. See `crates/ir/tests/ir_determinism_2673.rs` for
/// the probability argument: a hash-ordered leak over several items survives
/// this many runs only with negligible probability.
const RUNS: usize = 12;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn scratch(tag: &str) -> PathBuf {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&base).unwrap();
    base
}

fn zap_ir(file: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_zap"))
        .arg("ir")
        .arg(file)
        .output()
        .expect("spawn zap ir");
    assert!(
        out.status.success(),
        "zap ir {} failed:\n{}",
        file.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 ZIR")
}

/// Run `zap ir` on `file` `RUNS` times; every output must equal the first.
#[track_caller]
fn assert_stable(file: &Path) -> String {
    let first = zap_ir(file);
    for run in 1..RUNS {
        let again = zap_ir(file);
        if again != first {
            let a: Vec<&str> = first.lines().collect();
            let b: Vec<&str> = again.lines().collect();
            let at = a
                .iter()
                .zip(&b)
                .position(|(x, y)| x != y)
                .unwrap_or(a.len().min(b.len()));
            panic!(
                "zap ir {} differs on run {run} (first difference at line {}):\n  run 0: {:?}\n  run {run}: {:?}",
                file.display(),
                at + 1,
                a.get(at),
                b.get(at)
            );
        }
    }
    first
}

#[track_caller]
fn assert_stable_src(tag: &str, src: &str) -> String {
    let dir = scratch(tag);
    let file = dir.join("main.zap");
    std::fs::write(&file, src).unwrap();
    assert_stable(&file)
}

/// Line index of `func @<name>(` in the ZIR text.
#[track_caller]
fn func_line(zir: &str, name: &str) -> usize {
    let needle = format!("func @{name}(");
    zir.lines()
        .position(|l| l.contains(&needle))
        .unwrap_or_else(|| panic!("no `{needle}` in ZIR"))
}

/// The issue's repro: the merged golden with the `field_decorators` case.
#[test]
fn tail_meta_1_golden_is_stable() {
    assert_stable(&repo_root().join("tests/golden/tail_meta_1.zap"));
}

#[test]
fn field_validators_print_in_declaration_order() {
    let zir = assert_stable_src(
        "ir-det-validators",
        "\
struct Zed:
    @range(min=0, max=9)
    int64 z

struct Yak:
    @validate(max_len=3)
    str y

struct Plain:
    int64 p

struct Ant:
    @range(min=1, max=2)
    int64 a
    @validate(max_len=1)
    str b

struct Bee:
    @default(5)
    @range(min=0, max=10)
    int64 b

def main():
    print(Zed(z=1).z)
    print(Yak(y=\"a\").y)
    print(Plain(p=1).p)
    print(Ant(a=1, b=\"x\").a)
    print(Bee().b)
",
    );
    let lines: Vec<usize> = ["Zed", "Yak", "Ant", "Bee"]
        .iter()
        .map(|s| func_line(&zir, &format!("{s}____validate__")))
        .collect();
    assert!(
        lines.windows(2).all(|w| w[0] < w[1]),
        "validators not in source order: {lines:?}"
    );
    assert!(!zir.contains("func @Plain____validate__("));
}

/// Generics go through the monomorphizer, which the in-process `zapc_ir`
/// test does not run.
#[test]
fn monomorphized_program_is_stable() {
    assert_stable_src(
        "ir-det-mono",
        "\
struct Box[T]:
    T v

    def get(self) -> T:
        return self.v

struct Pair[A, B]:
    A a
    B b

    def swap(self) -> Pair[B, A]:
        return Pair(a=self.b, b=self.a)

enum Maybe[T]:
    Nothing
    Just(T value)

def first[T](list[T] xs) -> T:
    return xs[0]

def twice[T](T x) -> list[T]:
    return [x, x]

def main():
    print(Box(v=1).get())
    print(Box(v=\"s\").get())
    print(Box(v=2.5).get())
    print(Box(v=True).get())
    auto p = Pair(a=1, b=\"x\").swap()
    print(p.a)
    print(first([1, 2]))
    print(first([\"a\"]))
    print(len(twice(3)) + len(twice(\"q\")) + len(twice(1.0)))
    Maybe[int64] m = Maybe[int64].Just(4)
    Maybe[str] n = Maybe[str].Nothing
",
    );
}

#[test]
fn enums_derives_interfaces_generators_are_stable() {
    assert_stable_src(
        "ir-det-mixed",
        "\
interface Named:
    def name(self) -> str

enum Shape:
    Circle(float64 r)
    Rect(float64 w, float64 h)
    Dot

    def area(self) -> float64:
        match self:
            case Shape.Circle(r):
                return 3.14 * r * r
            case Shape.Rect(w, h):
                return w * h
            case Shape.Dot:
                return 0.0

@derive(Eq, Hash)
struct P:
    int64 x
    int64 y

    def name(self) -> str:
        return \"p\"

@derive(Eq, Hash)
struct Q:
    str s

    def name(self) -> str:
        return \"q\"

def count(int64 n):
    int64 i = 0
    while i < n:
        yield i
        i += 1

def show(Named x):
    print(x.name())

def main():
    print(Shape.Circle(1.0).area())
    show(P(x=1, y=2))
    show(Q(s=\"a\"))
    set[P] s = {P(x=1, y=2)}
    dict[Q, int64] d = {Q(s=\"a\"): 1}
    print(len(s) + len(d))
    for i in count(3):
        print(i)
    print((1, \"a\"), (2.0, True), (\"x\", 1, 2))
",
    );
}
