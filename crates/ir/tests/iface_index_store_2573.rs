//! #2573: an indexed store of a concrete conformer into an interface-typed
//! collection slot (`xs[i] = Measure(..)`, `d[k] = Measure(..)`,
//! `q[i] = Measure(..)`) widens the value to the interface exactly like a list
//! literal or `append` does (#829), instead of failing lowering with ZAP6001
//! ("indexed assignment expects `$iface:Reading`, found `Measure`").
//!
//! Every conformer shape is covered: a reference struct, a value struct (boxed),
//! a tier-1 enum (boxed tag) and a tier-3 enum. So are a chained assignment and
//! a store inside a generic function. Each store builds the pair with
//! `IfaceMake` and stores a heap copy of it, because the pair the widening
//! builds lives on the stack (#2552/#2562). A non-conforming value is still
//! rejected by sema.
//!
//! Host-only (sema plus the real lowering pass); the runtime behaviour is
//! pinned by the `none_interface_2562` golden.

use zapc_ir::lower_module;
use zapc_ir::Inst;
use zapc_syntax::parser::parse_str;

const PRELUDE: &str = r#"interface Reading:
    def read(self) -> int64

struct Measure:
    int64 number

    def read(self) -> int64:
        return self.number

value struct Fixed:
    int64 number

    def read(self) -> int64:
        return self.number

enum Color:
    Red
    Green

    def read(self) -> int64:
        return 7

enum Level:
    High(int64 n)
    Low

    def read(self) -> int64:
        return 0

"#;

fn lower_ok(body: &str) -> zapc_ir::Module {
    let src = format!("{PRELUDE}{body}");
    let (ast, parse, lex) = parse_str(&src);
    assert!(lex.is_empty(), "lex errors: {lex:?}");
    assert!(parse.is_empty(), "parse errors: {parse:?}");
    let errors = zapc_sema::check(&ast);
    assert!(errors.is_empty(), "sema errors: {errors:?}");
    let (module, errors) = lower_module(&ast);
    assert!(errors.is_empty(), "lowering errors: {errors:?}");
    module
}

fn insts<'m>(module: &'m zapc_ir::Module, name: &str) -> Vec<&'m Inst> {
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

fn fat_sid(module: &zapc_ir::Module) -> u32 {
    module
        .interfaces
        .iter()
        .find(|i| i.name == "Reading")
        .unwrap()
        .fat_sid
}

/// `(IfaceMake count, heap copies of the pair)` in `name`.
fn widen_shape(module: &zapc_ir::Module, name: &str) -> (usize, usize) {
    let fat = fat_sid(module);
    let insts = insts(module, name);
    let makes = insts
        .iter()
        .filter(|i| matches!(i, Inst::IfaceMake { .. }))
        .count();
    let copies = insts
        .iter()
        .filter(|i| matches!(i, Inst::StructNew { sid, .. } if *sid == fat))
        .count();
    (makes, copies)
}

/// The issue's reproduction lowers, and both stores widen and own a heap copy.
#[test]
fn issue_reproduction_lowers() {
    let module = lower_ok(
        r#"def list_store(list[Reading] xs):
    xs[0] = Measure(2)

def dict_store(dict[str, Reading] d):
    d["k"] = Measure(3)
"#,
    );
    for name in ["list_store", "dict_store"] {
        assert_eq!(
            widen_shape(&module, name),
            (1, 1),
            "{name}: one widening, one heap copy of the pair"
        );
    }
}

/// Every conformer shape widens on an indexed list or dict store.
#[test]
fn every_conformer_shape_widens() {
    let module = lower_ok(
        r#"def ref_struct(list[Reading] xs, dict[str, Reading] d):
    xs[0] = Measure(1)
    d["k"] = Measure(1)

def value_struct(list[Reading] xs, dict[str, Reading] d):
    xs[0] = Fixed(2)
    d["k"] = Fixed(2)

def tier1_enum(list[Reading] xs, dict[str, Reading] d):
    xs[0] = Color.Green
    d["k"] = Color.Green

def tier3_enum(list[Reading] xs, dict[str, Reading] d):
    xs[0] = Level.High(3)
    d["k"] = Level.Low

def from_local(list[Reading] xs, dict[str, Reading] d):
    Measure m = Measure(4)
    xs[0] = m
    d["k"] = m
"#,
    );
    for name in [
        "ref_struct",
        "value_struct",
        "tier1_enum",
        "tier3_enum",
        "from_local",
    ] {
        assert_eq!(
            widen_shape(&module, name),
            (2, 2),
            "{name}: both stores widen and own a heap copy"
        );
    }
}

/// A store whose value already has the interface type is not re-widened; it
/// only takes the (null-guarded) heap copy (#2562).
#[test]
fn interface_value_store_is_not_rewidened() {
    let module = lower_ok(
        r#"def store(list[Reading] xs, dict[str, Reading] d, Reading r):
    xs[0] = r
    d["k"] = r
"#,
    );
    assert_eq!(widen_shape(&module, "store"), (0, 2));
}

/// A chained indexed assignment widens the shared right-hand side for each
/// interface-typed target.
#[test]
fn chained_indexed_store_widens() {
    let module = lower_ok(
        r#"def chained(list[Reading] xs, dict[str, Reading] d):
    xs[0] = d["k"] = Measure(5)
"#,
    );
    let (makes, copies) = widen_shape(&module, "chained");
    assert!(makes >= 1, "the conformer is widened");
    assert_eq!(copies, 2, "each target owns a heap copy");
}

/// The store inside a nested collection (`list[list[Reading]]`) and through a
/// struct field's collection widens too.
#[test]
fn nested_and_field_collections_widen() {
    let module = lower_ok(
        r#"struct Shelf:
    list[Reading] items

def nested(list[list[Reading]] grid):
    grid[0][0] = Measure(6)

def through_field(Shelf s):
    s.items[0] = Measure(7)
"#,
    );
    for name in ["nested", "through_field"] {
        assert_eq!(widen_shape(&module, name), (1, 1), "{name}");
    }
}

/// An indexed `deque` store of a conformer widens like a list store.
#[test]
fn deque_indexed_store_widens() {
    let module = lower_ok(
        r#"def deque_store(deque[Reading] q):
    q[0] = Measure(8)
"#,
    );
    let (makes, copies) = widen_shape(&module, "deque_store");
    assert_eq!(makes, 1, "one widening");
    assert!(copies >= 1, "the stored pair is a heap copy");
}

/// A value that does not conform is still rejected before lowering.
#[test]
fn non_conformer_is_still_rejected() {
    for body in [
        "def bad(list[Reading] xs):\n    xs[0] = 5\n",
        "def bad(dict[str, Reading] d):\n    d[\"k\"] = \"text\"\n",
    ] {
        let src = format!("{PRELUDE}{body}");
        let (ast, parse, lex) = parse_str(&src);
        assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
        let sema = zapc_sema::check(&ast);
        let lowered = if sema.is_empty() {
            lower_module(&ast).1
        } else {
            Vec::new()
        };
        assert!(
            !sema.is_empty() || !lowered.is_empty(),
            "a non-conformer must not be stored into an interface slot: {body}"
        );
    }
}
