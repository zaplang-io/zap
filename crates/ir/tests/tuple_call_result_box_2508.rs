//! #2508 — a tuple (or flat value struct) returned **by value** lives in the
//! caller's `ret.spill` stack slot, which codegen hoists to the entry block:
//! one slot per call site, overwritten by every later execution of that call
//! and dead once the frame returns. Any store that outlives the expression
//! must therefore keep a heap copy.
//!
//! Host-only (no LLVM): `lower_module` runs monomorphization + lowering. Each
//! test pins that the function performing the store emits its OWN `StructNew`
//! of the tuple layout (the boxing copy) — before #2508 the raw spill address
//! was stored, so `r.append(kt(v))` in a loop printed the last value three
//! times, `sorted(key=kt)` compared equal keys, and a pointer could dangle.
//! The golden `concurrent_pr7_2068` proves the runtime behaviour under LLVM on
//! both collectors.
//!
//! The counter-tests pin that a tuple *display* (already a fresh heap
//! `StructNew` in the same block) is NOT copied a second time.

use zapc_ir::{lower_module, Inst, Module, Ty};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

/// The struct id of the inline `(int64, int64)` tuple layout.
fn pair_sid(m: &Module) -> u32 {
    m.structs
        .iter()
        .position(|s| !s.is_value && s.inline && s.fields == vec![Ty::I64, Ty::I64])
        .expect("an inline (int64, int64) tuple layout") as u32
}

/// Count `StructNew`s of struct id `sid` inside function `fname`.
fn structnew_count(m: &Module, fname: &str, sid: u32) -> usize {
    let f = m
        .funcs
        .iter()
        .find(|f| f.name == fname)
        .unwrap_or_else(|| panic!("no fn {fname}"));
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i, Inst::StructNew { sid: s, .. } if *s == sid))
        .count()
}

const KT: &str = r#"
def kt(int64 v) -> (int64, int64):
    return (v % 2, v)
"#;

/// Lower `KT` + `body` (the body of `def f():`) and count tuple `StructNew`s in
/// `f`.
fn copies_in_f(body: &str) -> usize {
    let src = format!("{KT}\ndef f():\n{body}\ndef main():\n    f()\n");
    let m = lower_ok(&src);
    structnew_count(&m, "f", pair_sid(&m))
}

#[test]
fn list_append_of_call_result_is_boxed() {
    assert_eq!(
        copies_in_f("    list[(int64, int64)] r = []\n    r.append(kt(1))\n"),
        1,
        "r.append(kt(v)) must store a heap copy of the stack-spilled tuple (#2508)"
    );
}

#[test]
fn list_append_of_display_is_not_copied_twice() {
    assert_eq!(
        copies_in_f("    list[(int64, int64)] r = []\n    r.append((1, 2))\n"),
        1,
        "a tuple display is already a fresh heap object; only its own StructNew"
    );
}

#[test]
fn list_insert_and_index_store_are_boxed() {
    assert_eq!(
        copies_in_f(
            "    list[(int64, int64)] r = [(0, 0)]\n    r.insert(0, kt(1))\n    r[0] = kt(2)\n"
        ),
        // the `(0, 0)` display + one copy per call-result store
        3
    );
}

#[test]
fn dict_value_key_and_set_member_are_boxed() {
    assert_eq!(
        copies_in_f(
            "    dict[int64, (int64, int64)] d = {}\n    d[1] = kt(1)\n    \
             dict[(int64, int64), int64] k = {}\n    k[kt(2)] = 1\n    \
             set[(int64, int64)] s = set[(int64, int64)]()\n    s.add(kt(3))\n"
        ),
        3
    );
}

#[test]
fn deque_and_heap_push_are_boxed() {
    assert_eq!(
        copies_in_f(
            "    auto q = deque[(int64, int64)]()\n    q.append(kt(1))\n    \
             auto h = heap[(int64, int64)]()\n    h.push(kt(2))\n"
        ),
        2
    );
}

#[test]
fn struct_field_from_call_result_is_boxed() {
    let src = format!(
        "{KT}\nstruct H:\n    (int64, int64) t\n\ndef f(H h) -> H:\n    h.t = kt(1)\n    \
         return H(t=kt(2))\n\ndef main():\n    auto h = f(H(t=(0, 0)))\n"
    );
    let m = lower_ok(&src);
    assert_eq!(
        structnew_count(&m, "f", pair_sid(&m)),
        2,
        "a tuple field assigned / constructed from a call result owns a heap copy"
    );
}

#[test]
fn tuple_display_field_from_call_result_is_boxed() {
    // `(kt(v), v)` is a nested (non-inline) tuple whose first field is a pointer:
    // it must point at a heap copy, not at kt's spill.
    assert_eq!(
        copies_in_f("    auto p = (kt(1), 1)\n    print(p)\n"),
        1,
        "the inner call result is copied; the outer display is a different layout"
    );
}

#[test]
fn nested_display_field_is_not_copied_twice() {
    assert_eq!(
        copies_in_f("    auto p = ((1, 2), 1)\n    print(p)\n"),
        1,
        "a nested tuple display is fresh; only its own StructNew"
    );
}

#[test]
fn optional_of_call_result_is_boxed() {
    assert_eq!(
        copies_in_f(
            "    list[Optional[(int64, int64)]] r = []\n    \
             Optional[(int64, int64)] o = kt(1)\n    r.append(o)\n"
        ),
        1
    );
}

#[test]
fn name_read_of_tuple_local_is_copied() {
    // `prev = cur` must not alias `cur`'s call-site spill, which the next
    // `cur = kt(v)` overwrites in place.
    assert_eq!(
        copies_in_f(
            "    (int64, int64) prev = (9, 9)\n    (int64, int64) cur = kt(1)\n    prev = cur\n    \
             print(prev)\n"
        ),
        // the `(9, 9)` display + the copy on `prev = cur`
        2
    );
}

#[test]
fn closure_capture_of_tuple_local_is_copied() {
    assert_eq!(
        copies_in_f(
            "    auto t = kt(1)\n    fn() -> (int64, int64) g = lambda: t\n    print(g())\n"
        ),
        1,
        "a closure captures a tuple local by value, as a heap copy"
    );
}

#[test]
fn comprehension_and_map_results_are_boxed() {
    assert!(copies_in_f("    auto r = [kt(v) for v in [1, 2]]\n    print(r)\n") >= 1);
    assert!(copies_in_f("    auto r = list(map(kt, [1, 2]))\n    print(r)\n") >= 1);
}

#[test]
fn sort_and_minmax_keys_are_boxed() {
    assert!(copies_in_f("    print(sorted([3, 1], key=kt))\n") >= 1);
    // min/max keep the running best key across later calls of the key site.
    assert!(copies_in_f("    print(min([3, 1], key=kt), max([3, 1], key=kt))\n") >= 2);
}

#[test]
fn channel_send_of_value_struct_call_result_is_boxed() {
    let src = "value struct V:\n    int64 a\n\ndef mk() -> V:\n    return V(a=1)\n\n\
               def f():\n    auto ch = channel[V](1)\n    ch <- mk()\n\n\
               def main():\n    f()\n";
    let m = lower_ok(src);
    let v = m.structs.iter().position(|s| s.name == "V").unwrap() as u32;
    assert_eq!(structnew_count(&m, "f", v), 1);
}

#[test]
fn global_store_of_call_result_is_boxed() {
    let src = format!(
        "{KT}\nlist[(int64, int64)] g = []\n(int64, int64) t = (0, 0)\n\n\
         def f():\n    t = kt(1)  # noqa\n\ndef main():\n    f()\n"
    );
    let m = lower_ok(&src);
    assert_eq!(structnew_count(&m, "f", pair_sid(&m)), 1);
}

#[test]
fn generator_yield_and_persisted_local_are_boxed() {
    // The yielded value rides in the heap `(value, true)` pair, and a tuple
    // local persisted across a `yield` outlives this `__next__` frame.
    let src = format!(
        "{KT}\ndef gen():\n    auto t = kt(1)\n    yield kt(2)\n    yield t\n\n\
         def main():\n    print(list(gen()))\n"
    );
    let m = lower_ok(&src);
    let sid = pair_sid(&m);
    let total: usize = m
        .funcs
        .iter()
        .filter(|f| f.name.contains("gen"))
        .map(|f| structnew_count(&m, &f.name, sid))
        .sum();
    assert!(
        total >= 2,
        "the yielded call result and the persisted local are heap copies, got {total}"
    );
}

#[test]
fn flat_value_struct_append_still_boxed() {
    // Regression guard: the value-struct boxing (D-0051) is unchanged.
    let src = "value struct V:\n    int64 a\n\ndef mk() -> V:\n    return V(a=1)\n\n\
               def f():\n    list[V] r = []\n    r.append(mk())\n\n\
               def main():\n    f()\n";
    let m = lower_ok(src);
    let v = m.structs.iter().position(|s| s.name == "V").unwrap() as u32;
    assert_eq!(structnew_count(&m, "f", v), 1);
}
