//! #2562: `None` is a valid value of every interface type (D-0014: interfaces
//! are nullable references), so every position that accepts an interface value
//! accepts `None`, and every operation that reads through the `{data, itable}`
//! pair is null-safe:
//!
//! - a call / keyword / default argument, a return, a field, a local, a tuple
//!   field, a list / dict element and a generic `T` bound to the interface all
//!   pass the null word through unchanged (no read of the pair);
//! - a heap copy of the pair for a collection element is null-guarded;
//! - a method call on an interface receiver raises a located, catchable
//!   `NullReferenceError` (#1489/#1493) instead of loading the itable through
//!   null;
//! - `print`/`str`/f-string of a `None` interface renders `None`;
//! - widening a null reference struct to an interface yields the `None`
//!   interface (so `r is None` holds), while a fresh constructor result, a value
//!   struct and a tier-3 enum conformer widen without a check;
//! - `print(..., file=None)` with an interface writer type writes to stdout, as
//!   in Python.
//!
//! These run sema plus the real lowering pass host-side (no LLVM). The runtime
//! behaviour is pinned by the `none_interface_2562` golden fixtures.

use zapc_ir::lower_module;
use zapc_ir::Inst;
use zapc_syntax::parser::parse_str;

/// Parse, sema-check and lower `src`, asserting no diagnostics at any stage.
fn lower_ok(src: &str) -> zapc_ir::Module {
    let (ast, parse, lex) = parse_str(src);
    assert!(lex.is_empty(), "lex errors: {lex:?}");
    assert!(parse.is_empty(), "parse errors: {parse:?}");
    let errors = zapc_sema::check(&ast);
    assert!(errors.is_empty(), "sema errors: {errors:?}");
    let (module, errors) = lower_module(&ast);
    assert!(errors.is_empty(), "lowering errors: {errors:?}");
    module
}

fn func<'m>(module: &'m zapc_ir::Module, name: &str) -> Vec<&'m Inst> {
    module
        .funcs
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no fn {name}"))
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .collect()
}

fn fat_sid(module: &zapc_ir::Module, iface: &str) -> u32 {
    module
        .interfaces
        .iter()
        .find(|i| i.name == iface)
        .unwrap_or_else(|| panic!("no interface {iface}"))
        .fat_sid
}

/// Values the function null-checks.
fn null_checked(insts: &[&Inst]) -> Vec<u32> {
    insts
        .iter()
        .filter_map(|i| match i {
            Inst::IsNull { val, .. } => Some(*val),
            _ => None,
        })
        .collect()
}

/// Values the function defines as the null constant.
fn null_consts(insts: &[&Inst]) -> Vec<u32> {
    insts
        .iter()
        .filter_map(|i| match i {
            Inst::NullConst { dest } => Some(*dest),
            _ => None,
        })
        .collect()
}

fn str_consts(insts: &[&Inst]) -> Vec<String> {
    insts
        .iter()
        .filter_map(|i| match i {
            Inst::StrConst { bytes, .. } => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        })
        .collect()
}

/// The argument lists of every direct call / invoke of `callee`.
fn call_args(insts: &[&Inst], callee: &str) -> Vec<Vec<u32>> {
    insts
        .iter()
        .filter_map(|i| match i {
            Inst::Call { func, args, .. } | Inst::Invoke { func, args, .. } if func == callee => {
                Some(args.clone())
            }
            _ => None,
        })
        .collect()
}

const ISSUE: &str = r#"interface Reading:
    def read(self) -> int64

def ignore(Reading item) -> int64:
    return 42

def main():
    print(ignore(None))
"#;

/// The issue's exact reproduction: sema accepts it, and the call passes the null
/// word straight through, with no copy or read of an interface pair anywhere.
#[test]
fn issue_reproduction_passes_the_null_word() {
    let module = lower_ok(ISSUE);
    let fat = fat_sid(&module, "Reading");
    let main = func(&module, "main");
    let calls = call_args(&main, "ignore");
    assert_eq!(calls.len(), 1, "one call of ignore");
    assert!(
        null_consts(&main).contains(&calls[0][0]),
        "the argument is the null constant: {calls:?}"
    );
    for name in ["main", "ignore"] {
        let insts = func(&module, name);
        assert!(
            !insts
                .iter()
                .any(|i| matches!(i, Inst::StructNew { sid, .. } if *sid == fat)),
            "{name}: no copy of the interface pair"
        );
        assert!(
            !insts.iter().any(|i| matches!(
                i,
                Inst::IfaceCall { .. }
                    | Inst::IfaceInvoke { .. }
                    | Inst::IfaceRender { .. }
                    | Inst::IfaceRenderInvoke { .. }
            )),
            "{name}: nothing reads through the pair"
        );
    }
}

/// The issue's program with no conforming type at all, and the same call made
/// with a conformer in the program, both lower identically at the call.
#[test]
fn issue_reproduction_with_a_conformer_in_the_program() {
    let module = lower_ok(
        r#"interface Reading:
    def read(self) -> int64

struct Measure:
    int64 number

    def read(self) -> int64:
        return self.number

def ignore(Reading item) -> int64:
    return 42

def main():
    print(ignore(None))
    print(ignore(Measure(1)))
"#,
    );
    let main = func(&module, "main");
    let calls = call_args(&main, "ignore");
    assert_eq!(calls.len(), 2);
    assert!(null_consts(&main).contains(&calls[0][0]));
    assert!(!null_consts(&main).contains(&calls[1][0]));
}

/// Every position the issue's scan covers accepts `None` for an interface type
/// and lowers cleanly.
#[test]
fn none_is_accepted_in_every_interface_position() {
    lower_ok(
        r#"interface Reading:
    def read(self) -> int64

struct Measure:
    int64 number

    def read(self) -> int64:
        return self.number

struct Holder:
    Reading item

struct Defaulted:
    Reading item = None

def ignore(Reading item) -> int64:
    return 42

def two(int64 n, Reading item) -> int64:
    return n

def defaulted(Reading item = None) -> bool:
    return item is None

def give() -> Reading:
    return None

def give_branch(bool b) -> Reading:
    if b:
        return Measure(1)
    return None

def first[T](list[T] xs) -> T:
    return xs[0]

def same[T](T x) -> T:
    return x

def main():
    print(ignore(None))
    print(ignore(item=None))
    print(two(1, None))
    print(two(item=None, n=2))
    print(defaulted())
    print(defaulted(None))
    print(defaulted(item=None))
    Reading r = give()
    Reading s = None
    r = None
    print(r is None)
    print(s is not None)
    print(give_branch(False) is None)
    list[Reading] xs = [None, Measure(1)]
    xs.append(None)
    xs[1] = None
    xs.insert(0, None)
    dict[str, Reading] d = {"a": None}
    d["b"] = None
    print(first(xs) is None)
    print(same(r) is None)
    Holder h = Holder(item=None)
    h.item = None
    print(Defaulted().item is None)
    auto t = (r, 1)
    print(t[0] is None)
    Optional[Reading] o = None
    print(o.is_none())
"#,
    );
}

/// A method call on an interface receiver null-checks the receiver and raises a
/// located `NullReferenceError` naming the method and interface (#1489/#1493),
/// both outside and inside a `try` (`IfaceCall` / `IfaceInvoke`).
#[test]
fn interface_method_call_is_null_guarded() {
    let module = lower_ok(
        r#"interface Reading:
    def read(self) -> int64
    def scaled(self, int64 k = 2) -> int64

def plain(Reading r) -> int64:
    return r.read()

def keyword(Reading r) -> int64:
    return r.scaled(k=3)

def defaulted(Reading r) -> int64:
    return r.scaled()

def guarded(Reading r) -> int64:
    try:
        return r.read()
    except NullReferenceError:
        return -1
"#,
    );
    for (name, method) in [
        ("plain", "read"),
        ("keyword", "scaled"),
        ("defaulted", "scaled"),
        ("guarded", "read"),
    ] {
        let insts = func(&module, name);
        let receivers: Vec<u32> = insts
            .iter()
            .filter_map(|i| match i {
                Inst::IfaceCall { iface, .. } | Inst::IfaceInvoke { iface, .. } => Some(*iface),
                _ => None,
            })
            .collect();
        assert_eq!(receivers.len(), 1, "{name}: one dispatch");
        assert!(
            null_checked(&insts).contains(&receivers[0]),
            "{name}: the receiver is null-checked before dispatch"
        );
        let msg = format!("null dereference calling method '{method}' on 'Reading'");
        assert!(
            str_consts(&insts).iter().any(|s| s.starts_with(&msg)),
            "{name}: located message {msg:?} in {:?}",
            str_consts(&insts)
        );
        assert!(
            insts.iter().any(|i| matches!(
                i,
                Inst::Call { func, .. } | Inst::Invoke { func, .. } if func == "zap_panic_typed"
            )),
            "{name}: raises through zap_panic_typed"
        );
    }
    // Inside `try` the dispatch is an invoke, so the raise reaches the handler.
    let guarded = func(&module, "guarded");
    assert!(guarded
        .iter()
        .any(|i| matches!(i, Inst::IfaceInvoke { .. })));
}

/// Rendering a `None` interface yields `"None"`; the renderer is only
/// dispatched on a non-null pair. Covers `print`, `str`, f-strings and a nested
/// struct-field interface.
#[test]
fn interface_render_is_null_guarded() {
    let module = lower_ok(
        r#"interface Reading:
    def read(self) -> int64

struct Holder:
    Reading item

def show(Reading r):
    print(r)

def text(Reading r) -> str:
    return str(r)

def fmt(Reading r) -> str:
    return f"<{r}>"

def nested(Holder h):
    print(h)
"#,
    );
    for name in ["show", "text", "fmt"] {
        let insts = func(&module, name);
        let rendered: Vec<u32> = insts
            .iter()
            .filter_map(|i| match i {
                Inst::IfaceRender { iface, .. } | Inst::IfaceRenderInvoke { iface, .. } => {
                    Some(*iface)
                }
                _ => None,
            })
            .collect();
        assert_eq!(rendered.len(), 1, "{name}: one renderer dispatch");
        assert!(
            null_checked(&insts).contains(&rendered[0]),
            "{name}: the pair is null-checked before rendering"
        );
        assert!(
            str_consts(&insts).iter().any(|s| s == "None"),
            "{name}: renders None"
        );
    }
    // The struct renderer renders its interface field through the same guard.
    let repr = func(&module, "Holder$repr$default");
    let rendered: Vec<u32> = repr
        .iter()
        .filter_map(|i| match i {
            Inst::IfaceRender { iface, .. } | Inst::IfaceRenderInvoke { iface, .. } => Some(*iface),
            _ => None,
        })
        .collect();
    assert_eq!(rendered.len(), 1);
    assert!(null_checked(&repr).contains(&rendered[0]));
}

/// A collection element owns a heap copy of the pair, and that copy is
/// null-guarded so a `None` element stays the null word. Before #2562 an
/// indexed store (`xs[i] = r`, `d[k] = r`) and a variadic / `**kwargs` element kept
/// a pointer to the caller's stack-backed pair instead of a heap copy.
#[test]
fn collection_element_copy_is_null_guarded() {
    let module = lower_ok(
        r#"interface Reading:
    def read(self) -> int64

def literal(Reading r) -> list[Reading]:
    return [r]

def append(list[Reading] xs, Reading r):
    xs.append(r)

def store(list[Reading] xs, Reading r):
    xs[0] = r

def insert(list[Reading] xs, Reading r):
    xs.insert(0, r)

def dict_store(dict[str, Reading] d, Reading r):
    d["k"] = r

def dict_literal(Reading r) -> dict[str, Reading]:
    return {"k": r}

def none_literal() -> list[Reading]:
    return [None]

def none_append(list[Reading] xs):
    xs.append(None)

def none_store(list[Reading] xs):
    xs[0] = None

def none_dict_store(dict[str, Reading] d):
    d["k"] = None

def gather(Reading... rs) -> list[Reading]:
    return rs

def variadic(Reading r) -> list[Reading]:
    return gather(r)

def collect(Reading **rs) -> dict[str, Reading]:
    return rs

def keywords(Reading r) -> dict[str, Reading]:
    return collect(a=r)
"#,
    );
    let fat = fat_sid(&module, "Reading");
    for name in [
        "literal",
        "append",
        "store",
        "insert",
        "dict_store",
        "dict_literal",
        "none_literal",
        "none_append",
        "none_store",
        "none_dict_store",
        "variadic",
        "keywords",
    ] {
        let insts = func(&module, name);
        let copies = insts
            .iter()
            .filter(|i| matches!(i, Inst::StructNew { sid, .. } if *sid == fat))
            .count();
        assert_eq!(copies, 1, "{name}: one heap copy of the element pair");
        assert!(
            !null_checked(&insts).is_empty(),
            "{name}: the element copy is null-guarded"
        );
    }
}

/// Widening a possibly-null reference struct to an interface checks it, so a
/// null struct becomes the `None` interface. A fresh constructor result, a
/// value struct and a tier-3 enum (whose unit variant is a null-pointer value)
/// widen with no check.
#[test]
fn struct_to_interface_widening_maps_null_to_none() {
    let module = lower_ok(
        r#"interface Reading:
    def read(self) -> int64

struct Measure:
    int64 number

    def read(self) -> int64:
        return self.number

value struct Fixed:
    int64 number

    def read(self) -> int64:
        return self.number

enum Level:
    High(int64 n)
    Low

    def read(self) -> int64:
        return 0

def from_param(Measure m) -> Reading:
    return m

def from_local() -> Reading:
    Measure m = None
    Reading r = m
    return r

def fresh() -> Reading:
    return Measure(1)

def from_value(Fixed f) -> Reading:
    return f

def from_enum(Level l) -> Reading:
    return l
"#,
    );
    let makes = |name: &str| -> (Vec<u32>, Vec<u32>) {
        let insts = func(&module, name);
        let data = insts
            .iter()
            .filter_map(|i| match i {
                Inst::IfaceMake { data, .. } => Some(*data),
                _ => None,
            })
            .collect();
        (data, null_checked(&insts))
    };
    for name in ["from_param", "from_local"] {
        let (data, checked) = makes(name);
        assert_eq!(data.len(), 1, "{name}: one widening");
        assert!(
            checked.contains(&data[0]),
            "{name}: a null struct widens to the None interface"
        );
    }
    for name in ["fresh", "from_value", "from_enum"] {
        let (data, checked) = makes(name);
        assert_eq!(data.len(), 1, "{name}: one widening");
        assert!(
            !checked.contains(&data[0]),
            "{name}: never-None data widens without a check"
        );
    }
}

/// `print(..., file=w)` with a `None` `TextWriter` writes to stdout (Python's
/// `file=None`); a non-null writer still dispatches `write`.
#[test]
fn print_to_a_none_writer_uses_stdout() {
    let module = lower_ok(
        r#"def emit(TextWriter w):
    print("x", file=w)

def emit_flush(TextWriter w):
    print("x", file=w, flush=True)
"#,
    );
    for name in ["emit", "emit_flush"] {
        let insts = func(&module, name);
        let writers: Vec<u32> = insts
            .iter()
            .filter_map(|i| match i {
                Inst::IfaceCall { iface, .. } | Inst::IfaceInvoke { iface, .. } => Some(*iface),
                _ => None,
            })
            .collect();
        assert!(!writers.is_empty(), "{name}: dispatches write");
        assert!(
            writers.iter().all(|w| null_checked(&insts).contains(w)),
            "{name}: the writer is null-checked"
        );
        assert_eq!(
            call_args(&insts, "zap_print_options").len(),
            1,
            "{name}: the None writer prints to stdout"
        );
    }
}

/// `Optional[Reading]` keeps its own None/unwrap path: no `NullReferenceError`
/// guard is added to `is_none` / `unwrap_or`, while a method call on the
/// unwrapped interface is guarded.
#[test]
fn optional_interface_paths_are_unchanged() {
    let module = lower_ok(
        r#"interface Reading:
    def read(self) -> int64

def none_check(Optional[Reading] o) -> bool:
    return o.is_none()

def read_through(Optional[Reading] o) -> int64:
    return o.unwrap().read()
"#,
    );
    let none_check = func(&module, "none_check");
    assert!(
        !str_consts(&none_check)
            .iter()
            .any(|s| s.starts_with("null dereference")),
        "is_none needs no null-dereference guard"
    );
    let read_through = func(&module, "read_through");
    assert!(str_consts(&read_through)
        .iter()
        .any(|s| s.starts_with("null dereference calling method 'read' on 'Reading'")));
}

/// A bare `None` argument to an interface method or a `spawn`ed function has
/// no type of its own; it lowers against the parameter type to the null word
/// instead of failing with ZAP6001 ("not supported by codegen") (#2562).
#[test]
fn none_argument_to_interface_method_and_spawn() {
    let module = lower_ok(
        r#"interface Reading:
    def read(self) -> int64
    def same(self, Reading other) -> bool

def compare(Reading r) -> bool:
    return r.same(None)

def worker(Reading item, channel[int64] done):
    if item is None:
        done <- 1

def launch(channel[int64] done):
    spawn worker(None, done)
"#,
    );
    let compare = func(&module, "compare");
    let args: Vec<Vec<u32>> = compare
        .iter()
        .filter_map(|i| match i {
            Inst::IfaceCall { args, .. } | Inst::IfaceInvoke { args, .. } => Some(args.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(args.len(), 1);
    assert!(
        null_consts(&compare).contains(&args[0][0]),
        "the None argument is the null word: {args:?}"
    );
    let launch = func(&module, "launch");
    let spawned: Vec<Vec<u32>> = launch
        .iter()
        .filter_map(|i| match i {
            Inst::Spawn { args, .. } => Some(args.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(spawned.len(), 1);
    assert!(
        null_consts(&launch).contains(&spawned[0][0]),
        "the spawned None argument is the null word: {spawned:?}"
    );
}
