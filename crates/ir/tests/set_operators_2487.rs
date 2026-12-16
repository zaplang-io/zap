//! #2487: lowering of Python's set operators. `a | b`, `a & b`, `a - b`,
//! `a ^ b` build a fresh set (both operands untouched) from the same
//! composition the named methods use (`zap_set_copy`, `zap_set_items`
//! snapshots, `add` / `contains` / `discard` keyed by the element kind); the
//! in-place forms `|=` `&=` `-=` `^=` mutate the left set itself (no copy, no
//! new set), so every alias of it sees the change, as with CPython's
//! `set.__ior__` family. Host-only (parse + mono + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Func, Inst, Module};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

#[track_caller]
fn lower_err(src: &str) -> String {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty());
    let (_, errs) = lower_module(&ast);
    assert!(!errs.is_empty(), "expected a lowering error");
    errs.iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("\n")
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

/// Lower `body` after two `set[int64]` bindings `a = {1, 2}` / `b = {2, 3}`
/// and return the counts of the set-algebra runtime calls it adds beyond
/// those two displays.
fn algebra(body: &str) -> (usize, usize, usize, usize, usize) {
    let m = lower_ok(&format!(
        "def main():\n    set[int64] a = {{1, 2}}\n    set[int64] b = {{2, 3}}\n{body}\n"
    ));
    let f = main_fn(&m);
    (
        count(f, "zap_set_copy"),
        count(f, "zap_set_new") - 2,
        count(f, "zap_set_items"),
        count(f, "zap_set_contains_i64"),
        count(f, "zap_set_discard_i64"),
    )
}

#[test]
fn union_copies_the_left_and_adds_the_right() {
    let (copy, new, items, contains, discard) = algebra("    print(len(a | b))");
    assert_eq!((copy, new, contains, discard), (1, 0, 0, 0));
    assert_eq!(items, 1, "one snapshot of the right operand");
}

#[test]
fn intersection_and_difference_filter_into_a_new_set() {
    for op in ["&", "-"] {
        let (copy, new, items, contains, discard) = algebra(&format!("    print(len(a {op} b))"));
        assert_eq!(
            (copy, new, items, contains, discard),
            (0, 1, 1, 1, 0),
            "{op}"
        );
    }
}

#[test]
fn symmetric_difference_filters_then_adds_the_missing() {
    let (copy, new, items, contains, discard) = algebra("    print(len(a ^ b))");
    assert_eq!((copy, new, items, contains, discard), (0, 1, 2, 2, 0));
}

#[test]
fn in_place_forms_never_allocate_a_set() {
    for op in ["|=", "&=", "-=", "^="] {
        let (copy, new, _, _, _) = algebra(&format!("    a {op} b\n    print(len(a))"));
        assert_eq!((copy, new), (0, 0), "{op} must mutate `a` in place");
    }
}

#[test]
fn in_place_intersection_and_difference_discard_from_the_left() {
    for op in ["&=", "-="] {
        let (_, _, items, contains, discard) = algebra(&format!("    a {op} b"));
        assert_eq!((items, contains, discard), (1, 1, 1), "{op}");
    }
    let (_, _, items, contains, discard) = algebra("    a ^= b");
    assert_eq!((items, contains, discard), (1, 1, 1));
    let (_, _, items, contains, discard) = algebra("    a |= b");
    assert_eq!((items, contains, discard), (1, 0, 0));
}

#[test]
fn the_in_place_result_is_the_same_object() {
    // `a |= b` stores back the very value it loaded (no new set), so an alias
    // `c = a` taken before sees the change.
    let m = lower_ok(
        "def main():\n    set[int64] a = {1}\n    set[int64] c = a\n    a |= {2}\n    print(len(c))\n",
    );
    let f = main_fn(&m);
    assert_eq!(count(f, "zap_set_copy"), 0);
    // Only the two displays (`{1}`, `{2}`) build sets.
    assert_eq!(count(f, "zap_set_new"), 2);
}

#[test]
fn element_kinds_select_the_runtime_entry() {
    let m = lower_ok(
        "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\n\
         def main():\n    set[str] s = {\"a\"}\n    set[str] t = {\"b\"}\n    print(len(s & t))\n\
         \x20   set[float64] f = {1.5}\n    f -= {1.5}\n    set[P] p = {P(1)}\n    print(len(p ^ {P(2)}))\n",
    );
    let f = main_fn(&m);
    assert!(count(f, "zap_set_contains_str") >= 1, "{:?}", calls(f));
    assert!(count(f, "zap_set_discard_f64") >= 1, "{:?}", calls(f));
    assert!(count(f, "zap_set_contains_fn") >= 1, "{:?}", calls(f));
}

#[test]
fn augmented_index_and_field_targets() {
    let m = lower_ok(
        "struct H:\n    set[int64] s\n\n\
         def main():\n    H h = H({1})\n    h.s |= {4}\n    list[set[int64]] ls = [{1}]\n    ls[0] -= {1}\n\
         \x20   dict[str, set[int64]] d = {\"k\": {1}}\n    d[\"k\"] ^= {2}\n    print(len(h.s), len(ls[0]), len(d[\"k\"]))\n",
    );
    let f = main_fn(&m);
    assert_eq!(count(f, "zap_set_copy"), 0, "{:?}", calls(f));
}

#[test]
fn chained_operators_lower() {
    let (copy, new, _, _, _) = algebra("    print(len(a | b & a - b ^ a))");
    // `a - b` (new), `b & ..` (new), `.. ^ a` (new), `a | ..` (copy).
    assert_eq!((copy, new), (1, 3));
}

#[test]
fn mismatched_element_kinds_are_a_lowering_error_without_sema() {
    let e = lower_err(
        "def main():\n    set[int64] a = {1}\n    set[str] s = {\"x\"}\n    print(len(a | s))\n",
    );
    assert!(e.contains("same element type"), "{e}");
}
