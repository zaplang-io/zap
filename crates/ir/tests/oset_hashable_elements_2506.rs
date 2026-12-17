//! #2506 — `oset[T]` takes any hashable element, as `set[T]` does: a struct
//! (with `__hash__` / `__eq__`), a tuple, an `Optional`, or a float. Before,
//! such an `oset` passed sema and failed in lowering with an unlocated
//! ZAP6001 ("a oset of a struct/tuple/complex element is not supported yet").
//!
//! Host-only (no LLVM): pins the runtime entry point each element kind reaches
//! (`_fn` with the element's hash/eq function pointers, `_f64`, `_ptr`,
//! `_i64`), the `OSET_ELEM_*` tag passed to `zap_oset_new`, and that an added
//! struct / tuple member is a heap copy (#2508). The golden
//! `concurrent_pr7_2068` (case `oset_hashable_elements_2506`) runs them.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn lower_errs(src: &str) -> Vec<String> {
    let (ast, _, _) = parse_str(src);
    let (_, errs) = lower_module(&ast);
    errs.into_iter().map(|e| e.message).collect()
}

fn main_calls(m: &Module) -> Vec<String> {
    let f = m.funcs.iter().find(|f| f.name == "main").expect("main");
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => Some(func.clone()),
            _ => None,
        })
        .collect()
}

#[track_caller]
fn has(calls: &[String], f: &str) {
    assert!(calls.iter().any(|c| c == f), "missing {f} in {calls:?}");
}

const P: &str = "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\n";

#[test]
fn issue_repro_lowers() {
    let m = lower_ok(&format!(
        "{P}def main():\n    oset[P] o = oset[P]()\n    o.add(P(1))\n    \
         oset[Optional[int64]] q = oset[Optional[int64]]()\n    q.add(None)\n    \
         print(P(1) in o, len(q))\n"
    ));
    let c = main_calls(&m);
    has(&c, "zap_oset_add_fn");
    has(&c, "zap_oset_contains_fn");
}

#[test]
fn struct_element_uses_the_fn_key_path() {
    let m = lower_ok(&format!(
        "{P}def main():\n    oset[P] o = oset[P]([P(1), P(2)])\n    print(o.contains(P(1)), o.get(0).x)\n"
    ));
    let c = main_calls(&m);
    has(&c, "zap_oset_add_fn");
    has(&c, "zap_oset_contains_fn");
    has(&c, "zap_oset_get_ptr");
}

#[test]
fn tuple_element_uses_the_fn_key_path() {
    let m = lower_ok(
        "def main():\n    oset[(int64, str)] o = oset[(int64, str)]()\n    o.add((1, \"a\"))\n    \
         print((1, \"a\") in o, list(o))\n",
    );
    let c = main_calls(&m);
    has(&c, "zap_oset_add_fn");
    has(&c, "zap_oset_contains_fn");
    has(&c, "zap_oset_items");
}

#[test]
fn optional_element_lifts_a_bare_member_and_none() {
    let m = lower_ok(
        "def main():\n    oset[Optional[int64]] q = oset[Optional[int64]]()\n    q.add(None)\n    \
         q.add(1)\n    print(1 in q, None in q, q.contains(None), q.contains(2))\n",
    );
    let c = main_calls(&m);
    has(&c, "zap_oset_add_fn");
    has(&c, "zap_oset_contains_fn");
}

#[test]
fn float_element_uses_the_f64_path() {
    let m = lower_ok(
        "def main():\n    oset[float64] f = oset[float64]([1.5, 2.5])\n    f.add(3.0)\n    \
         print(2.5 in f, f.get(0), list(f))\n",
    );
    let c = main_calls(&m);
    has(&c, "zap_oset_add_f64");
    has(&c, "zap_oset_contains_f64");
    has(&c, "zap_oset_get_f64");
}

#[test]
fn scalar_and_str_elements_are_unchanged() {
    let m = lower_ok(
        "def main():\n    oset[int64] a = oset[int64]([1, 2])\n    oset[str] b = oset[str]()\n    \
         b.add(\"x\")\n    print(1 in a, \"x\" in b, a.get(0), b.get(0))\n",
    );
    let c = main_calls(&m);
    for f in [
        "zap_oset_add_i64",
        "zap_oset_contains_i64",
        "zap_oset_add_ptr",
        "zap_oset_contains_ptr",
    ] {
        has(&c, f);
    }
}

#[test]
fn element_kind_tags() {
    // `zap_oset_new(kind)`: 0 = i64, 1 = str, 2 = struct/tuple/Optional, 3 = float.
    let m = lower_ok(&format!(
        "{P}def main():\n    auto a = oset[int64]()\n    auto b = oset[str]()\n    \
         auto c = oset[P]()\n    auto d = oset[float64]()\n    auto e = oset[(int64, int64)]()\n    \
         print(len(a) + len(b) + len(c) + len(d) + len(e))\n"
    ));
    let f = m.funcs.iter().find(|f| f.name == "main").unwrap();
    let insts: Vec<&Inst> = f.blocks.iter().flat_map(|b| &b.insts).collect();
    let consts: std::collections::HashMap<u32, i64> = insts
        .iter()
        .filter_map(|i| match i {
            Inst::IConst { dest, val } => Some((*dest, *val)),
            _ => None,
        })
        .collect();
    let tags: Vec<i64> = insts
        .iter()
        .filter_map(|i| match i {
            Inst::Call { func, args, .. } if func == "zap_oset_new" => {
                consts.get(&args[0]).copied()
            }
            _ => None,
        })
        .collect();
    assert_eq!(tags, vec![0, 1, 2, 3, 2]);
}

#[test]
fn added_tuple_call_result_is_a_heap_copy() {
    let m = lower_ok(
        "def kt(int64 v) -> (int64, int64):\n    return (v, v)\n\n\
         def main():\n    oset[(int64, int64)] o = oset[(int64, int64)]()\n    o.add(kt(1))\n    \
         print(len(o))\n",
    );
    let f = m.funcs.iter().find(|f| f.name == "main").unwrap();
    let news = f
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i, Inst::StructNew { .. }))
        .count();
    assert!(news >= 1, "the added call result is copied to the heap");
}

#[test]
fn oset_equality_and_iteration_of_struct_elements_lower() {
    lower_ok(&format!(
        "{P}def main():\n    oset[P] a = oset[P]([P(1)])\n    oset[P] b = oset[P]([P(1)])\n    \
         print(a == b)\n    for p in a:\n        print(p.x)\n"
    ));
}

#[test]
fn an_unhashable_element_is_refused() {
    let errs = lower_errs("def main():\n    auto a = oset[list[int64]]()\n    print(len(a))\n");
    assert!(
        errs.iter().any(|e| e.contains("hashable")),
        "expected a hashability error, got {errs:?}"
    );
}
