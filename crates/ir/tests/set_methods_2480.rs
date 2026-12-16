//! #2480: lowering of the built-in `set[T]` mutation and set-algebra methods.
//! The single-member primitives are runtime calls (`zap_set_discard_*`,
//! `zap_set_remove_*`, `zap_set_pop_*`, `zap_set_clear`, `zap_set_copy`), keyed
//! by the element kind exactly like `add` / `in`; a raising one (`remove`,
//! `pop`) is a `throwing_call` (`invoke` inside a `try`). The algebra is
//! composed from those plus `add` / `contains` over a `zap_set_items` snapshot,
//! with every intermediate set an IR value. Host-only (parse + mono + lower,
//! no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Func, Inst, Module, Term};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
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

/// Every runtime call in `f`, in order, with whether it is an `invoke`.
fn calls(f: &Func) -> Vec<(String, bool)> {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            Inst::Call { func, .. } => Some((func.clone(), false)),
            Inst::Invoke { func, .. } => Some((func.clone(), true)),
            _ => None,
        })
        .collect()
}

fn count(f: &Func, callee: &str) -> usize {
    calls(f).iter().filter(|(c, _)| c == callee).count()
}

fn invoked(f: &Func, callee: &str) -> bool {
    calls(f).iter().any(|(c, inv)| c == callee && *inv)
}

fn in_try(body: &str) -> String {
    format!("def main():\n    try:\n{body}\n    except Exception:\n        print(\"caught\")\n")
}

#[test]
fn discard_dispatches_on_the_element_kind() {
    let m = lower_ok(
        "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\n\
         def main():\n    set[int64] a = {1}\n    a.discard(1)\n    set[str] b = {\"x\"}\n    b.discard(\"x\")\n\
         \x20   set[float64] c = {1.5}\n    c.discard(1.5)\n    set[P] d = {P(1)}\n    d.discard(P(1))\n\
         \x20   set[bool] e = {True}\n    e.discard(True)\n",
    );
    let f = main_fn(&m);
    assert_eq!(count(f, "zap_set_discard_i64"), 2, "{:?}", calls(f));
    assert_eq!(count(f, "zap_set_discard_str"), 1);
    assert_eq!(count(f, "zap_set_discard_f64"), 1);
    assert_eq!(count(f, "zap_set_discard_fn"), 1);
}

#[test]
fn remove_and_pop_are_invoked_inside_try() {
    let m = lower_ok(&in_try(
        "        set[int64] a = {1, 2}\n        a.remove(1)\n        print(a.pop())\n\
         \x20       set[str] t = {\"q\"}\n        t.remove(\"q\")\n        set[float64] f = {2.5}\n        print(f.pop())",
    ));
    let f = main_fn(&m);
    for callee in [
        "zap_set_remove_i64",
        "zap_set_pop_i64",
        "zap_set_remove_str",
        "zap_set_pop_f64",
    ] {
        assert!(
            invoked(f, callee),
            "{callee} must be an invoke: {:?}",
            calls(f)
        );
    }
}

#[test]
fn pop_reads_back_at_the_element_type() {
    let m = lower_ok(
        "def main():\n    set[str] t = {\"q\"}\n    str s = t.pop()\n    print(s)\n\
         \x20   set[bool] b = {True}\n    bool x = b.pop()\n    print(x)\n",
    );
    let f = main_fn(&m);
    assert_eq!(count(f, "zap_set_pop_ptr"), 1, "{:?}", calls(f));
    assert_eq!(count(f, "zap_set_pop_i64"), 1, "{:?}", calls(f));
}

#[test]
fn clear_and_copy_are_single_runtime_calls() {
    let m = lower_ok(
        "def main():\n    set[int64] a = {1}\n    set[int64] c = a.copy()\n    a.clear()\n    print(len(c))\n",
    );
    let f = main_fn(&m);
    assert_eq!(count(f, "zap_set_clear"), 1);
    assert_eq!(count(f, "zap_set_copy"), 1);
}

#[test]
fn union_copies_the_receiver_and_adds_each_operand() {
    let m = lower_ok(
        "def main():\n    set[int64] a = {1}\n    set[int64] b = {2}\n    print(len(a.union(b, [3])))\n",
    );
    let f = main_fn(&m);
    assert_eq!(count(f, "zap_set_copy"), 1, "{:?}", calls(f));
    // The set operand is walked through a snapshot; the list through the
    // general iteration protocol. Every member is added to the copy.
    assert!(count(f, "zap_set_items") >= 1);
    assert!(count(f, "zap_set_add_i64") >= 3, "{:?}", calls(f));
}

#[test]
fn update_never_copies() {
    let m = lower_ok(
        "def main():\n    set[int64] a = {1}\n    set[int64] b = {2}\n    a.update(b, [3])\n    print(len(a))\n",
    );
    let f = main_fn(&m);
    assert_eq!(count(f, "zap_set_copy"), 0, "{:?}", calls(f));
}

#[test]
fn intersection_and_difference_probe_the_operand() {
    for name in ["intersection", "difference"] {
        let m = lower_ok(&format!(
            "def main():\n    set[int64] a = {{1, 2}}\n    set[int64] b = {{2}}\n    print(len(a.{name}(b)))\n"
        ));
        let f = main_fn(&m);
        assert!(
            count(f, "zap_set_contains_i64") >= 1,
            "{name}: {:?}",
            calls(f)
        );
        assert!(count(f, "zap_set_items") >= 1, "{name}");
    }
}

#[test]
fn update_family_mutates_through_discard_and_add() {
    let m = lower_ok(
        "def main():\n    set[int64] a = {1, 2}\n    set[int64] b = {2, 3}\n\
         \x20   a.intersection_update(b)\n    a.difference_update(b)\n    a.symmetric_difference_update(b)\n    print(len(a))\n",
    );
    let f = main_fn(&m);
    assert!(count(f, "zap_set_discard_i64") >= 3, "{:?}", calls(f));
    assert!(count(f, "zap_set_add_i64") >= 1, "{:?}", calls(f));
}

#[test]
fn non_set_operand_is_collected_into_a_temporary_set() {
    let m = lower_ok(
        "def main():\n    set[int64] a = {1, 2}\n    print(a.issubset([1, 2, 3]))\n    print(a.isdisjoint(range(5, 9)))\n",
    );
    let f = main_fn(&m);
    // One temporary set per non-set operand, built with `zap_set_new`.
    assert!(count(f, "zap_set_new") >= 2, "{:?}", calls(f));
}

#[test]
fn struct_members_carry_their_key_functions() {
    let m = lower_ok(
        "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\n\
         def main():\n    set[P] a = {P(1)}\n    set[P] b = {P(2)}\n    print(len(a.symmetric_difference(b)))\n    print(a.issuperset(b))\n",
    );
    let f = main_fn(&m);
    assert!(count(f, "zap_set_contains_fn") >= 2, "{:?}", calls(f));
    assert!(count(f, "zap_set_add_fn") >= 1, "{:?}", calls(f));
}

#[test]
fn keyword_arguments_are_rejected() {
    let msg = lower_err("def main():\n    set[int64] a = {1}\n    a.discard(x=1)\n");
    assert!(msg.contains("positional-only"), "{msg}");
}

#[test]
fn unknown_method_lists_the_whole_surface() {
    let msg = lower_err("def main():\n    set[int64] a = {1}\n    a.frob()\n");
    assert!(msg.contains("symmetric_difference_update"), "{msg}");
}

#[test]
fn every_method_lowers_with_a_well_formed_cfg() {
    let m = lower_ok(
        "def main():\n    set[int64] s = {1, 2, 3}\n    set[int64] o = {3, 4}\n\
         \x20   print(len(s.union(o)), len(s.intersection(o)), len(s.difference(o)))\n\
         \x20   print(len(s.symmetric_difference(o)), s.issubset(o), s.issuperset(o), s.isdisjoint(o))\n\
         \x20   s.update(o)\n    s.intersection_update(o)\n    s.difference_update(o)\n\
         \x20   s.symmetric_difference_update(o)\n    s.discard(3)\n    print(len(s.copy()))\n    s.clear()\n",
    );
    let f = main_fn(&m);
    // Every block ends in a terminator that targets an existing block.
    let n = f.blocks.len();
    for b in &f.blocks {
        match &b.term {
            Term::Br(t) => assert!((*t as usize) < n),
            Term::BrIf {
                then_bb, else_bb, ..
            } => {
                assert!((*then_bb as usize) < n && (*else_bb as usize) < n)
            }
            _ => {}
        }
    }
}
