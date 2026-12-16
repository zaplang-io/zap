//! #2486: a set display against a declared `set[Optional[T]]` lowers each
//! member against the `Optional[T]` context, like a list display: a bare `None`
//! is the tagged none and a bare `T` is wrapped in `Some` before it is hashed
//! and stored. Before, `{None}` failed ("not supported by codegen") and
//! `{1, None}` failed ("set elements must all have the same representation").
//! Host-only (parse + mono + lower, no LLVM).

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

#[test]
fn issue_repro_lowers() {
    let m = lower_ok(
        "def main():\n    list[Optional[int64]] xs = [None, 1]\n    \
         set[Optional[int64]] os = {None, 1}\n    print(len(xs), len(os))\n",
    );
    let f = main_fn(&m);
    // Both members go through the struct-key (`fn`) path of `Optional[int64]`.
    let adds = calls(f)
        .into_iter()
        .filter(|c| c == "zap_set_add_fn")
        .count();
    assert_eq!(adds, 2, "{:?}", calls(f));
}

#[test]
fn none_in_any_position_and_alone() {
    for d in [
        "{None, 1}",
        "{1, None}",
        "{None}",
        "{1, 2}",
        "{None, None, 3}",
    ] {
        lower_ok(&format!(
            "def main():\n    set[Optional[int64]] os = {d}\n    print(len(os), None in os)\n"
        ));
    }
}

#[test]
fn str_float_and_bool_payloads() {
    lower_ok("def main():\n    set[Optional[str]] a = {\"a\", None}\n    print(len(a))\n");
    lower_ok("def main():\n    set[Optional[float64]] f = {None, 1.5}\n    print(len(f))\n");
    lower_ok("def main():\n    set[Optional[bool]] b = {True, None}\n    print(len(b))\n");
}

#[test]
fn argument_return_and_reassignment_contexts() {
    lower_ok(
        "def f(set[Optional[int64]] s) -> int64:\n    return len(s)\n\n\
         def g() -> set[Optional[int64]]:\n    return {None, 3}\n\n\
         def main():\n    set[Optional[int64]] os = {1}\n    os = {None, 2}\n    print(f({None, 2}), len(g()), len(os))\n",
    );
}

#[test]
fn an_optional_member_is_stored_as_is() {
    lower_ok(
        "def main():\n    Optional[int64] v = None\n    set[Optional[int64]] os = {v, 1}\n    print(len(os))\n",
    );
}

#[test]
fn a_plain_set_display_is_unchanged() {
    let m = lower_ok("def main():\n    set[int64] s = {1, 2}\n    print(len(s))\n");
    let f = main_fn(&m);
    assert_eq!(
        calls(f).iter().filter(|c| *c == "zap_set_add_i64").count(),
        2
    );
}

#[test]
fn a_bare_value_probe_is_wrapped_in_some() {
    // `1 in os` / `os.discard(1)` / `os.remove(1)` probe with `Some(1)`, so they
    // hash and compare like the stored member (before: "'in' element has the
    // wrong type for this set").
    let m = lower_ok(
        "def main():\n    set[Optional[int64]] os = {None, 1}\n    \
         print(1 in os, 2 not in os, None in os)\n    os.discard(1)\n    \
         set[Optional[str]] t = {\"a\"}\n    print(\"a\" in t)\n    t.discard(\"a\")\n    \
         try:\n        os.remove(1)\n    except KeyError:\n        print(\"missing\")\n",
    );
    let f = main_fn(&m);
    let c = calls(f);
    assert!(
        c.iter().filter(|x| *x == "zap_set_contains_fn").count() >= 3,
        "{c:?}"
    );
    assert!(c.iter().any(|x| x == "zap_set_discard_fn"), "{c:?}");
    assert!(c.iter().any(|x| x == "zap_set_remove_fn"), "{c:?}");
}
