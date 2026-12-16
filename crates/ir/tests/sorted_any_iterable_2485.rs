//! #2485: `sorted(iterable)` (and `sum(iterable)`, which had the same gap)
//! over any iterable — a set, an oset, a dict (its keys), a variadic tuple, a
//! range, a str, a generator — collects the iterable into a fresh list, as
//! `list(iterable)` does, then sorts / reduces it. Before, both raised an
//! unlocated "expects a list, tuple, or bytes value" ZAP6001. An empty
//! container keeps its static element kind (no first element fixes it).
//! Host-only (parse + mono + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Elem, Func, Inst, Module, Ty};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn main_fn(m: &Module) -> &Func {
    m.funcs.iter().find(|f| f.name == "main").expect("main")
}

fn calls(f: &Func) -> Vec<String> {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => Some(func.clone()),
            _ => None,
        })
        .collect()
}

fn count(f: &Func, callee: &str) -> usize {
    calls(f).iter().filter(|c| *c == callee).count()
}

/// The types of every `alloca`-stored local named by a `list[...]` binding are
/// hard to find, so check the value types instead: every `zap_list_new`
/// result's final type.
fn new_list_types(f: &Func) -> Vec<Ty> {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            Inst::Call {
                dest: Some(d),
                func,
                ..
            } if func == "zap_list_new" => Some(f.value_ty(*d)),
            _ => None,
        })
        .collect()
}

const GEN: &str = "def gen():\n    yield 3\n    yield 1\n\n";

#[test]
fn issue_repro_lowers() {
    let m = lower_ok("def main():\n    set[int64] s = {2, 1}\n    print(sorted(s))\n");
    let f = main_fn(&m);
    assert_eq!(new_list_types(f), vec![Ty::List(Elem::I64)]);
}

#[test]
fn every_iterable_kind_lowers() {
    for (decl, arg) in [
        ("set[int64] x = {2, 1}", "x"),
        ("set[str] x = {\"b\", \"a\"}", "x"),
        ("oset[int64] x = oset[int64]()", "x"),
        ("dict[str, int64] x = {\"b\": 1}", "x"),
        ("tuple[int64] x = tuple([3, 1])", "x"),
        ("int64 x = 0", "range(4)"),
        ("str x = \"cab\"", "x"),
        ("int64 x = 0", "gen()"),
        ("int64 x = 0", "(3, 1, 2)"),
    ] {
        lower_ok(&format!(
            "{GEN}def main():\n    {decl}\n    print(sorted({arg}))\n    print(sorted({arg}, reverse=True))\n"
        ));
    }
}

#[test]
fn the_collected_list_has_the_element_kind() {
    let m = lower_ok(
        "def main():\n    set[str] s = {\"b\"}\n    list[str] r = sorted(s)\n    \
         dict[float64, int64] d = {1.5: 1}\n    list[float64] k = sorted(d)\n    print(r, k)\n",
    );
    let tys = new_list_types(main_fn(&m));
    assert!(tys.contains(&Ty::List(Elem::Ptr)), "{tys:?}");
    assert!(tys.contains(&Ty::List(Elem::F64)), "{tys:?}");
}

#[test]
fn an_empty_set_keeps_its_static_element_kind() {
    let m = lower_ok(
        "def main():\n    set[str] e = set[str]()\n    list[str] r = sorted(e)\n    print(r)\n",
    );
    assert_eq!(new_list_types(main_fn(&m)), vec![Ty::List(Elem::Ptr)]);
}

#[test]
fn the_set_is_snapshotted_not_copied_as_a_list() {
    let m = lower_ok("def main():\n    set[int64] s = {2, 1}\n    print(sorted(s))\n");
    let f = main_fn(&m);
    // The list is built fresh; the caller's set is never `zap_list_copy`'d.
    assert_eq!(count(f, "zap_list_copy"), 0);
    assert_eq!(count(f, "zap_list_new"), 1);
}

#[test]
fn a_list_is_still_copied_not_collected() {
    let m = lower_ok("def main():\n    list[int64] l = [2, 1]\n    print(sorted(l))\n");
    let f = main_fn(&m);
    assert_eq!(count(f, "zap_list_copy"), 1);
}

#[test]
fn key_function_with_a_set() {
    lower_ok(
        "def neg(int64 v) -> int64:\n    return -v\n\n\
         def main():\n    set[int64] s = {1, 3}\n    print(sorted(s, key=neg, reverse=True))\n",
    );
}

#[test]
fn sum_over_any_iterable() {
    for arg in ["{1, 2}", "{1.5, 2.0}", "range(4)", "tuple([1, 2])"] {
        lower_ok(&format!(
            "def main():\n    print(sum({arg}))\n    print(sum({arg}, 10))\n"
        ));
    }
    lower_ok("def main():\n    dict[int64, str] d = {1: \"a\"}\n    print(sum(d))\n");
    lower_ok("def main():\n    oset[int64] o = oset[int64]()\n    print(sum(o))\n");
}
