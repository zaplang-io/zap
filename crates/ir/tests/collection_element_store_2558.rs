//! #2558 (lowering half): the element stores sema admits all lower, and the
//! representation checks lowering keeps as a backstop name the source.
//!
//! - An integer stored into a `float64` element is widened (`SIToFP`) by
//!   `list.append`, a sliced store's display, `set.add` / `remove` / `discard`
//!   / `update`, `x in s`, `oset.add` / `contains` and `heap.push` /
//!   `replace` / `pushpop`, as `list.insert`, indexed stores and displays
//!   already did. Before, each failed with an unlocated ZAP6001.
//! - A bare `T` added to a `set[Optional[T]]` (`add`, `update`) is wrapped in
//!   `Some`, as a display member is (#2486).
//! - Lowered WITHOUT sema (as here), a mismatched store still fails, but the
//!   error now carries the span of the offending value.
//!
//! Host-only (parse + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{CastKind, Func, Inst, Module};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors for {src:?}: {errs:?}");
    module
}

fn main_fn(m: &Module) -> &Func {
    m.funcs.iter().find(|f| f.name == "main").expect("main")
}

fn insts(f: &Func) -> impl Iterator<Item = &Inst> {
    f.blocks.iter().flat_map(|b| b.insts.iter())
}

fn calls(f: &Func) -> Vec<String> {
    insts(f)
        .filter_map(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => Some(func.clone()),
            _ => None,
        })
        .collect()
}

/// The number of integer-to-float conversions in `main`.
fn int_to_float(f: &Func) -> usize {
    insts(f)
        .filter(|i| {
            matches!(
                i,
                Inst::Cast {
                    kind: CastKind::SIToFP,
                    ..
                }
            )
        })
        .count()
}

/// Lower `body` inside `main` (after `decl`) and return `main`'s conversions
/// and calls.
fn lower_main(decl: &str, body: &str) -> (usize, Vec<String>) {
    let src = format!("def main():\n    int64 n = 3\n    {decl}\n    {body}\n");
    let m = lower_ok(&src);
    let f = main_fn(&m);
    (int_to_float(f), calls(f))
}

#[track_caller]
fn assert_widens(decl: &str, body: &str, call: &str) {
    let (conv, calls) = lower_main(decl, body);
    assert!(conv >= 1, "no SIToFP for {body:?}");
    assert!(
        calls.iter().any(|c| c == call),
        "{body:?} does not call {call}: {calls:?}"
    );
}

// --- integer into a float element --------------------------------------------

#[test]
fn list_append_widens_an_int_into_a_float_list() {
    assert_widens("list[float64] xs = []", "xs.append(1)", "zap_list_push_f64");
    assert_widens("list[float64] xs = []", "xs.append(n)", "zap_list_push_f64");
    let (conv, _) = lower_main("int32 m = 2\n    list[float64] xs = []", "xs.append(m)");
    assert_eq!(conv, 1);
}

#[test]
fn a_sliced_store_builds_its_display_against_the_target() {
    assert_widens(
        "list[float64] xs = []",
        "xs[0:0] = [1, n]",
        "zap_list_set_slice",
    );
    let (conv, _) = lower_main("list[float64] xs = []", "xs[0:0] = [1, n]");
    assert_eq!(conv, 2, "each display element is converted");
    // A bare `None` / payload in the display takes the Optional element type.
    lower_ok(
        "def main():\n    list[Optional[int64]] xs = []\n    xs[0:0] = [None, 1]\n    \
         print(len(xs))\n",
    );
}

#[test]
fn set_mutators_and_membership_widen_an_int() {
    let decl = "set[float64] s = set[float64]()";
    assert_widens(decl, "s.add(1)", "zap_set_add_f64");
    assert_widens(decl, "s.remove(n)", "zap_set_remove_f64");
    assert_widens(decl, "s.discard(2)", "zap_set_discard_f64");
    assert_widens(decl, "s.update([1, 2])", "zap_set_add_f64");
    assert_widens(decl, "print(1 in s)", "zap_set_contains_f64");
    assert_widens(decl, "print(n not in s)", "zap_set_contains_f64");
}

#[test]
fn oset_add_and_contains_widen_an_int() {
    let decl = "oset[float64] o = oset[float64]()";
    assert_widens(decl, "o.add(1)", "zap_oset_add_f64");
    assert_widens(decl, "print(o.contains(n))", "zap_oset_contains_f64");
    assert_widens(decl, "print(n in o)", "zap_oset_contains_f64");
}

#[test]
fn heap_push_replace_and_pushpop_widen_an_int() {
    let decl = "auto h = heap[float64]([1.5])";
    assert_widens(decl, "h.push(1)", "zap_heap_push_f64");
    assert_widens(decl, "print(h.replace(n))", "zap_heap_replace_f64");
    assert_widens(decl, "print(h.pushpop(2))", "zap_heap_pushpop_f64");
}

#[test]
fn a_float_element_store_of_a_float_is_unchanged() {
    // No conversion when the value is already a float.
    let (conv, _) = lower_main("list[float64] xs = []", "xs.append(1.5)");
    assert_eq!(conv, 0);
    let (conv, _) = lower_main("set[float64] s = set[float64]()", "s.add(2.5)");
    assert_eq!(conv, 0);
}

// --- a bare payload into a set[Optional[T]] ------------------------------------

#[test]
fn set_add_and_update_wrap_a_bare_payload_in_some() {
    for body in ["s.add(1)", "s.add(n)", "s.update([1, 2])", "s.add(None)"] {
        let (_, calls) = lower_main("set[Optional[int64]] s = set[Optional[int64]]()", body);
        assert!(
            calls.iter().any(|c| c == "zap_set_add_fn"),
            "{body:?}: {calls:?}"
        );
    }
}

// --- located backstops (lowering without sema) ----------------------------------

/// Lower `src` (no sema) and return the single error's message and span start.
#[track_caller]
fn lower_err(src: &str) -> (String, usize) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    let (_, errs) = lower_module(&ast);
    assert!(!errs.is_empty(), "expected a lowering error for {src:?}");
    let e = &errs[0];
    let span = e
        .span
        .unwrap_or_else(|| panic!("unlocated lowering error {:?} for {src:?}", e.message));
    (e.message.clone(), span.start as usize)
}

/// The backstop for `stmt` (after `decl`) is located at the last `at` in it.
#[track_caller]
fn assert_located(decl: &str, stmt: &str, at: &str, needle: &str) {
    let src =
        format!("def main():\n    str s0 = \"g/b\"\n    auto c = s0[1]\n    {decl}\n    {stmt}\n");
    let (msg, start) = lower_err(&src);
    assert!(msg.contains(needle), "message {msg:?} lacks {needle:?}");
    let want = src.find(stmt).unwrap() + stmt.rfind(at).unwrap();
    assert_eq!(start, want, "{stmt:?}: {msg:?} not located at {at:?}");
}

#[test]
fn issue_repro_backstop_is_located_at_the_argument() {
    assert_located(
        "list[str] ls = [\"/\"]",
        "ls.append(c)",
        "c",
        "append() value has the wrong element type",
    );
}

#[test]
fn every_element_store_backstop_is_located() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "list[int64] xs = []",
            "xs.append(1.5)",
            "1.5",
            "append() value",
        ),
        (
            "set[int64] s = set[int64]()",
            "s.add(\"a\")",
            "\"a\"",
            "add() value",
        ),
        (
            "set[int64] s = set[int64]()",
            "s.remove(\"a\")",
            "\"a\"",
            "set.remove() argument",
        ),
        (
            "set[int64] s = set[int64]()",
            "s.discard(1.5)",
            "1.5",
            "set.discard() argument",
        ),
        (
            "set[int64] s = set[int64]()",
            "s.update([\"a\"])",
            "[\"a\"]",
            "set operand element",
        ),
        (
            "set[int64] s = set[int64]()",
            "print(\"a\" in s)",
            "\"a\"",
            "'in' element",
        ),
        (
            "oset[int64] o = oset[int64]()",
            "o.add(\"a\")",
            "\"a\"",
            "add() value",
        ),
        (
            "oset[int64] o = oset[int64]()",
            "print(o.contains(1.5))",
            "1.5",
            "contains() value",
        ),
        (
            "auto h = heap[int64]([1])",
            "h.push(\"a\")",
            "\"a\"",
            "push() value",
        ),
        (
            "auto h = heap[int64]([1])",
            "print(h.replace(1.5))",
            "1.5",
            "replace() value",
        ),
        (
            "auto h = heap[int64]([1])",
            "print(h.pushpop(1.5))",
            "1.5",
            "pushpop() value",
        ),
        (
            "list[str] xs = [\"a\"]",
            "xs[0] = 1",
            "xs[0]",
            "indexed assignment expects",
        ),
        (
            "dict[str, str] d = {}",
            "d[\"k\"] = 1",
            "d[\"k\"]",
            "indexed assignment expects",
        ),
        (
            "list[int64] xs = []",
            "xs[0:1] = [\"a\"]",
            "\"a\"",
            "list element expects",
        ),
        (
            "list[int64] xs = []\n    list[str] ys = [\"a\"]",
            "xs[0:1] = ys",
            "ys",
            "sliced assignment requires",
        ),
        (
            "list[int64] xs = []",
            "xs.append([1.5])",
            "[1.5]",
            "append() value",
        ),
        (
            "list[list[int64]] xs = []",
            "xs.append([1.5])",
            "1.5",
            "list element expects",
        ),
        (
            "deque[str] q = deque[str]()",
            "q.extend([1])",
            "1",
            "list element expects",
        ),
        (
            "deque[str] q = deque[str]()\n    list[int64] li = [1]",
            "q.extend(li)",
            "li",
            "indexed assignment expects",
        ),
    ];
    for (decl, stmt, at, needle) in cases {
        assert_located(decl, stmt, at, needle);
    }
}
