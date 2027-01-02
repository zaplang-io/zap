//! `zap ir` output is deterministic (zaplang-io/zap#2673).
//!
//! Lowering the same program must produce byte-identical ZIR every time, and
//! the functions it synthesizes must come out in declaration order. A
//! `HashMap` whose iteration order reached `Module::funcs` (the
//! `{Struct}____validate__` field-validator methods, built from
//! `StructCtx.field_checks`) made `zap ir` differ between runs, which broke the
//! byte-identity checks the capability-table PRs (#2645) rely on.
//!
//! Each std `HashMap` gets its own random hash keys, so lowering the same
//! source repeatedly inside one process is enough to surface hash-order leaks:
//! every lowering builds fresh maps with fresh keys. These tests are the
//! walled garden: any future `HashMap`/`HashSet` iteration that reaches emitted
//! order fails them.

use zapc_ir::{lower_module_opts_with_types, Module};
use zapc_syntax::parser::parse_str;

/// How many times each program is lowered. With six validated structs a
/// hash-ordered emit matches declaration order with probability 1/720 per run,
/// so 24 runs make a false pass practically impossible.
const RUNS: usize = 24;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, parse_errors, lex_errors) = parse_str(src);
    assert!(lex_errors.is_empty(), "{lex_errors:?}");
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (type_errors, _, types) = zapc_sema::analyze_types(&ast);
    assert!(type_errors.is_empty(), "{type_errors:?}");
    let (module, errors) = lower_module_opts_with_types(&ast, false, &types);
    assert!(errors.is_empty(), "{errors:?}");
    module
}

fn func_names(m: &Module) -> Vec<String> {
    m.funcs.iter().map(|f| f.name.clone()).collect()
}

/// Lower `src` `RUNS` times; every rendered module and function order must be
/// identical to the first. Returns the first module for further assertions.
#[track_caller]
fn assert_deterministic(src: &str) -> Module {
    let first = lower_ok(src);
    let text = first.to_string();
    let names = func_names(&first);
    for run in 1..RUNS {
        let again = lower_ok(src);
        assert_eq!(
            func_names(&again),
            names,
            "function order differs on run {run}"
        );
        assert!(
            again.to_string() == text,
            "rendered ZIR differs on run {run}"
        );
    }
    first
}

/// Index of the function named `name` in the module, panicking if absent.
#[track_caller]
fn pos(m: &Module, name: &str) -> usize {
    m.funcs
        .iter()
        .position(|f| f.name == name)
        .unwrap_or_else(|| panic!("missing function {name}: {:?}", func_names(m)))
}

const VALIDATED: &str = "\
struct Alpha:
    @validate(max_len=4)
    str name

struct Bravo:
    @range(min=0, max=9)
    int64 n

struct Plain:
    int64 x

struct Charlie:
    @validate(max_len=2)
    str a
    @range(min=1, max=5)
    int64 b

struct Delta:
    @range(min=-3, max=3)
    int64 d

struct Echo:
    @validate(max_len=8)
    str e

struct Foxtrot:
    @default(7)
    @range(min=0, max=100)
    int64 f

def main():
    print(Alpha(name=\"ab\").name)
    print(Bravo(n=3).n)
    print(Plain(x=1).x)
    print(Charlie(a=\"z\", b=2).b)
    print(Delta(d=0).d)
    print(Echo(e=\"hi\").e)
    print(Foxtrot().f)
";

#[test]
fn field_validators_are_emitted_in_declaration_order_every_time() {
    let m = assert_deterministic(VALIDATED);
    let order = [
        "Alpha____validate__",
        "Bravo____validate__",
        "Charlie____validate__",
        "Delta____validate__",
        "Echo____validate__",
        "Foxtrot____validate__",
    ];
    let positions: Vec<usize> = order.iter().map(|n| pos(&m, n)).collect();
    assert!(
        positions.windows(2).all(|w| w[0] < w[1]),
        "validators not in declaration order: {:?}",
        order.iter().zip(&positions).collect::<Vec<_>>()
    );
    // A struct with no field checks gets no validator.
    assert!(!func_names(&m).iter().any(|n| n == "Plain____validate__"));
}

#[test]
fn validators_follow_declaration_order_not_name_order() {
    // Declared Zulu, Mike, Alpha: source order, not alphabetical.
    let src = "\
struct Zulu:
    @range(min=0, max=1)
    int64 z

struct Mike:
    @validate(max_len=3)
    str m

struct Alpha:
    @range(min=0, max=2)
    int64 a

def main():
    print(Zulu(z=0).z)
    print(Mike(m=\"a\").m)
    print(Alpha(a=1).a)
";
    let m = assert_deterministic(src);
    let z = pos(&m, "Zulu____validate__");
    let mi = pos(&m, "Mike____validate__");
    let a = pos(&m, "Alpha____validate__");
    assert!(z < mi && mi < a, "order was Zulu={z} Mike={mi} Alpha={a}");
}

#[test]
fn validated_struct_with_methods_is_deterministic() {
    let src = "\
struct Temp:
    @range(min=-50, max=60)
    int64 c

    def f(self) -> int64:
        return self.c * 9 // 5 + 32

struct Label:
    @validate(max_len=5)
    str s

    def shout(self) -> str:
        return self.s.upper()

def main():
    print(Temp(c=20).f())
    print(Label(s=\"abc\").shout())
";
    let m = assert_deterministic(src);
    assert!(pos(&m, "Temp____validate__") < pos(&m, "Label____validate__"));
}

#[test]
fn generic_instantiations_are_deterministic() {
    let src = "\
struct Box[T]:
    T v

    def get(self) -> T:
        return self.v

struct Pair[A, B]:
    A a
    B b

def first[T](list[T] xs) -> T:
    return xs[0]

def main():
    print(Box(v=1).get())
    print(Box(v=\"s\").get())
    print(Box(v=2.5).get())
    print(Box(v=True).get())
    auto p = Pair(a=1, b=\"x\")
    auto q = Pair(a=\"y\", b=2.0)
    print(p.a)
    print(q.b)
    print(first([1, 2]))
    print(first([\"a\"]))
    print(first([1.5]))
";
    assert_deterministic(src);
}

#[test]
fn enums_are_deterministic() {
    let src = "\
enum Color:
    Red
    Green
    Blue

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

enum Token:
    Num(int64 n)
    Word(str w)
    End

def main():
    print(Shape.Circle(1.0).area())
    print(Shape.Rect(2.0, 3.0).area())
    print(Shape.Dot.area())
    auto t = Token.Word(\"x\")
    print(Color.Green == Color.Green)
";
    assert_deterministic(src);
}

#[test]
fn derives_interfaces_and_generators_are_deterministic() {
    let src = "\
interface Named:
    def name(self) -> str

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
    show(P(x=1, y=2))
    show(Q(s=\"a\"))
    set[P] s = {P(x=1, y=2)}
    dict[Q, int64] d = {Q(s=\"a\"): 1}
    print(len(s) + len(d))
    for i in count(3):
        print(i)
";
    assert_deterministic(src);
}
