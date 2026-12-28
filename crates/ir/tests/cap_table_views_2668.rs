//! Lowering's side of the borrowed-view cells of the capability table (epic
//! #2645, decisions/lang/2668-view-index-slice-iter.md): `v[i]` (#2668), a
//! stepped slice `v[a:b:k]` (#2670), iteration (#2676), `int in bytesview`
//! (#2677) and `str(v)` / `bytes(v)` (#2678).
//!
//! These host-side checks (no LLVM, no sema) pin the SHAPE of the emitted
//! code: which runtime entry point each cell calls, whether it is an `invoke`
//! (an out-of-range index raises a catchable `IndexError`, a zero step a
//! catchable `ValueError`), and that the borrow is kept where it can be:
//! indexing, iteration and the byte probe read the backing in place and never
//! materialize the window (`zap_strview_to_str`). The front end is pinned by
//! `crates/sema/tests/cap_table_views_2668.rs`; the printed values end to end
//! by the `cap_views_2668` golden on CI.

use zapc_ir::{lower_module, Func, Inst, Module};
use zapc_syntax::parser::parse_str;

fn parse(src: &str) -> zapc_syntax::ast::Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}\n{src}");
    ast
}

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (module, errs) = lower_module(&parse(src));
    assert!(errs.is_empty(), "lower errors: {errs:?}\n{src}");
    module
}

#[track_caller]
fn lower_err(src: &str) -> zapc_ir::LowerError {
    let (_, errs) = zapc_ir::without_backstop_assertions(|| lower_module(&parse(src)));
    assert!(!errs.is_empty(), "expected a lowering error\n{src}");
    errs.into_iter().next().unwrap()
}

#[track_caller]
fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no function `{name}` in the module"))
}

/// Every runtime call in `f`, as `(callee, is_invoke)`.
fn calls(f: &Func) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            match inst {
                Inst::Call { func, .. } => out.push((func.clone(), false)),
                Inst::Invoke { func, .. } => out.push((func.clone(), true)),
                _ => {}
            }
        }
    }
    out
}

fn main_of(decls: &str, body: &str) -> String {
    let mut s = String::from("def main():\n");
    for line in decls.lines().chain(body.lines()) {
        s.push_str("    ");
        s.push_str(line);
        s.push('\n');
    }
    s
}

/// The calls `main` makes when `src` lowers.
#[track_caller]
fn main_calls(src: &str) -> Vec<(String, bool)> {
    calls(func(&lower_ok(src), "main"))
}

#[track_caller]
fn assert_call(src: &str, want: &str, invoke: bool) {
    let got = main_calls(src);
    assert!(
        got.iter().any(|(c, i)| c == want && *i == invoke),
        "expected {} to {want}, got {got:?}\n{src}",
        if invoke { "an invoke" } else { "a plain call" }
    );
}

#[track_caller]
fn assert_no_call(src: &str, unwanted: &str) {
    let got = main_calls(src);
    assert!(
        !got.iter().any(|(c, _)| c == unwanted),
        "{unwanted} must not be called, got {got:?}\n{src}"
    );
}

const SV: &str = "str s = \"héllo\"\nstrview v = s.view()";
const BV: &str = "bytes b = b\"hello\"\nbytesview v = b.view()";

const INDEXES: [&str; 9] = [
    "0", "-1", "100", "True", "n", "n - 1", "int8(1)", "uint8(2)", "usize(0)",
];

// --- #2668: v[i] ---------------------------------------------------------------

#[test]
fn index_a_strview_reads_the_backing_through_an_invoke() {
    for i in INDEXES {
        let src = main_of(
            &format!("{SV}\nint64 n = 1"),
            &format!("char c = v[{i}]\nprint(c)"),
        );
        assert_call(&src, "zap_strview_index", true);
        assert_no_call(&src, "zap_strview_to_str");
        assert_no_call(&src, "zap_str_index");
    }
}

#[test]
fn index_a_bytesview_reads_the_backing_through_an_invoke() {
    for i in INDEXES {
        let src = main_of(
            &format!("{BV}\nint64 n = 1"),
            &format!("int64 x = v[{i}]\nprint(x)"),
        );
        assert_call(&src, "zap_bytesview_index", true);
        assert_no_call(&src, "zap_strview_to_str");
        assert_no_call(&src, "zap_bytes_index");
    }
}

#[test]
fn index_a_view_inside_try_unwinds_to_the_handler() {
    for (decl, rt) in [(SV, "zap_strview_index"), (BV, "zap_bytesview_index")] {
        let src = main_of(
            decl,
            "try:\n    print(v[9])\nexcept IndexError:\n    print(\"caught\")",
        );
        assert_call(&src, rt, true);
    }
}

#[test]
fn index_a_view_of_a_view_reads_the_sub_window() {
    // `v.view(1)[0]` builds the sub-view's fields, then indexes them.
    let src = main_of(SV, "print(v.view(1)[0])");
    assert_call(&src, "zap_strview_sub_off", false);
    assert_call(&src, "zap_strview_index", true);
    let src = main_of(BV, "print(v[1:][0])");
    assert_call(&src, "zap_bytesview_sub_off", false);
    assert_call(&src, "zap_bytesview_index", true);
}

#[test]
fn a_non_integer_view_index_is_a_located_error() {
    for decl in [SV, BV] {
        let e = lower_err(&main_of(decl, "print(v[1.5])"));
        assert!(e.span.is_some(), "{e:?}");
        assert!(!e.message.contains('$'), "{e:?}");
    }
}

#[test]
fn writing_through_a_view_stays_a_located_error() {
    for (decl, ty) in [(SV, "strview"), (BV, "bytesview")] {
        for stmt in ["v[0] = v[1]", "del v[0]"] {
            let e = lower_err(&main_of(decl, stmt));
            assert!(e.message.contains(ty), "{e:?}");
            assert!(e.span.is_some(), "{e:?}");
        }
    }
}

// --- #2670: stepped slices -----------------------------------------------------

const STEPPED: [&str; 9] = [
    "[::2]",
    "[::-1]",
    "[1::2]",
    "[-1::-2]",
    "[4:1:-1]",
    "[None:None:-1]",
    "[::k]",
    "[::0]",
    "[int32(1):uint8(4):int8(2)]",
];

#[test]
fn stepped_slice_of_a_strview_copies_through_an_invoke() {
    for form in STEPPED {
        let src = main_of(
            &format!("{SV}\nint64 k = 2"),
            &format!("auto t = v{form}\nprint(t)"),
        );
        assert_call(&src, "zap_strview_slice", true);
        // A copy: no sub-view is built, and the window is not materialized
        // first and then sliced.
        assert_no_call(&src, "zap_strview_sub_off");
        assert_no_call(&src, "zap_strview_to_str");
        assert_no_call(&src, "zap_str_slice");
    }
}

#[test]
fn stepped_slice_of_a_bytesview_copies_through_an_invoke() {
    for form in STEPPED {
        let src = main_of(
            &format!("{BV}\nint64 k = 2"),
            &format!("auto t = v{form}\nprint(len(t))"),
        );
        assert_call(&src, "zap_bytesview_slice", true);
        assert_no_call(&src, "zap_bytesview_sub_off");
        assert_no_call(&src, "zap_strview_to_str");
        assert_no_call(&src, "zap_bytes_slice");
    }
}

#[test]
fn unit_slices_of_a_view_stay_sub_views() {
    for (decl, sub, copy) in [
        (SV, "zap_strview_sub_off", "zap_strview_slice"),
        (BV, "zap_bytesview_sub_off", "zap_bytesview_slice"),
    ] {
        for form in ["[1:3]", "[1:]", "[:]", "[1:3:1]", "[::None]", "[None:2]"] {
            let src = main_of(decl, &format!("auto w = v{form}\nprint(len(w))"));
            assert_call(&src, sub, false);
            assert_no_call(&src, copy);
        }
    }
}

#[test]
fn a_stepped_slice_result_is_an_owned_value() {
    // The result is a plain `str` / `bytes`: owned methods lower on it.
    assert_call(
        &main_of(SV, "print(v[::2].upper())"),
        "zap_strview_slice",
        true,
    );
    assert_call(
        &main_of(BV, "print(v[::2].hex())"),
        "zap_bytesview_slice",
        true,
    );
}

// --- #2676: iteration ----------------------------------------------------------

#[test]
fn for_over_a_strview_walks_the_window_in_place() {
    for body in [
        "for c in v:\n    print(c)",
        "for c in v:\n    if c == 'l':\n        break\n    print(c)",
        "for c in v:\n    if c == 'l':\n        continue\n    print(c)",
        "print([c for c in v])",
        "print(set(v))",
        "print(list(v))",
    ] {
        let src = main_of(SV, body);
        assert_call(&src, "zap_str_cp_at_byte", false);
        assert_call(&src, "zap_str_adv_byte", false);
        assert_no_call(&src, "zap_strview_to_str");
    }
}

#[test]
fn for_over_a_bytesview_walks_the_window_in_place() {
    for body in [
        "for x in v:\n    print(x)",
        "for x in v:\n    if x == 108:\n        break\n    print(x)",
        "print([x for x in v])",
        "print(sum(v))",
        "print(list(v))",
    ] {
        let src = main_of(BV, body);
        assert_call(&src, "zap_bytes_index", false);
        assert_no_call(&src, "zap_strview_to_str");
    }
}

#[test]
fn a_generator_can_yield_from_a_view_loop() {
    // The backing and the window bounds survive a `yield` in the loop body
    // (they are spilled like the `str` / `bytes` loops' handles, I#453).
    for (sig, decl) in [
        (
            "def chars(str s):",
            "    strview v = s.view(1)\n    for c in v:\n        yield c\n",
        ),
        (
            "def bytes_of(bytes b):",
            "    bytesview v = b.view(1)\n    for x in v:\n        yield x\n",
        ),
    ] {
        let src = format!("{sig}\n{decl}\ndef main():\n    pass\n");
        lower_ok(&src);
    }
}

#[test]
fn a_tuple_target_over_a_view_is_rejected_like_str() {
    // `for a, b in v`: each element is a scalar, as for `str` / `bytes`.
    for decl in [SV, BV] {
        let e = lower_err(&main_of(decl, "for a, b in v:\n    print(a)"));
        assert!(!e.message.contains('$'), "{e:?}");
    }
}

// --- #2677: int in bytesview -----------------------------------------------------

#[test]
fn int_in_a_bytesview_scans_the_window() {
    for probe in ["108", "0", "256", "-1", "n", "uint8(104)", "int32(104)"] {
        for op in ["in", "not in"] {
            let src = main_of(
                &format!("{BV}\nint64 n = 104"),
                &format!("print({probe} {op} v)"),
            );
            assert_call(&src, "zap_bytesview_has_byte", false);
            assert_no_call(&src, "zap_strview_contains");
            assert_no_call(&src, "zap_strview_to_str");
        }
    }
}

#[test]
fn bytes_in_a_bytesview_is_still_a_subsequence_search() {
    for probe in ["b\"ll\"", "v", "b.view(1, 3)"] {
        let src = main_of(BV, &format!("print({probe} in v)"));
        assert_call(&src, "zap_strview_contains", false);
        assert_no_call(&src, "zap_bytesview_has_byte");
    }
}

// --- #2678: str(v) / bytes(v) ------------------------------------------------------

#[test]
fn str_and_bytes_of_a_view_materialize_the_window() {
    for decl in [SV, BV] {
        for conv in ["str(v)", "bytes(v)", "str(v[1:3])", "bytes(v.view(1))"] {
            let src = main_of(decl, &format!("auto t = {conv}\nprint(len(t))"));
            assert_call(&src, "zap_strview_to_str", false);
        }
    }
}

#[test]
fn str_of_a_bytesview_renders_like_print() {
    // `str(w)` is what `print(w)` shows: the `b'…'` form of `str(bytes)`.
    let a = main_calls(&main_of(BV, "print(v)"));
    let b = main_calls(&main_of(BV, "print(str(v))"));
    assert_eq!(a, b);
    let a = main_calls(&main_of(SV, "print(v)"));
    let b = main_calls(&main_of(SV, "print(str(v))"));
    assert_eq!(a, b);
}
