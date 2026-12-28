//! Lowering's side of the capability table's slice rows (#2643, Discussion
//! #2637, epic #2645): load `c[lo:hi:step]` and store `xs[lo:hi:step] = ys`.
//!
//! Lowering repeats sema's lookup on its concrete ZIR type, then emits the
//! strategy the cell names. These host-side checks (no LLVM, no sema) pin the
//! SHAPE of every `Lower` cell's emitted code — the runtime entry point, and
//! whether it is an `invoke` (a zero step raises a catchable `ValueError`) —
//! the fields a fixed tuple's slice keeps, the literal-`None` bound (#2661),
//! and that a `Reject` cell is a located error naming the source type. The
//! front-end cells are pinned by `crates/sema/tests/cap_table_2643.rs`; the
//! agreement assertion runs over the corpus in the #2621 gate (the
//! `cap_slice_2643` golden covers every `Lower` cell); the printed values are
//! pinned end to end by that golden on CI.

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

/// `src` lowers and `main` calls `func`, as an `invoke` when `invoke`.
#[track_caller]
fn assert_call(src: &str, want: &str, invoke: bool) {
    let m = lower_ok(src);
    let got = calls(func(&m, "main"));
    assert!(
        got.iter().any(|(c, i)| c == want && *i == invoke),
        "expected {} to {want}, got {got:?}\n{src}",
        if invoke { "an invoke" } else { "a plain call" }
    );
}

#[track_caller]
fn assert_err(src: &str, needles: &[&str]) -> zapc_ir::LowerError {
    let e = lower_err(src);
    for n in needles {
        assert!(e.message.contains(n), "message should mention `{n}`: {e:?}");
    }
    assert!(!e.message.contains('$'), "a mangled name leaked: {e:?}");
    e
}

/// Every slice form over integer bounds, including a literal `None` in each
/// position (#2661).
const FORMS: &[&str] = &[
    "[1:3]",
    "[1:]",
    "[:2]",
    "[:]",
    "[-3:-1]",
    "[-100:100]",
    "[3:1]",
    "[::2]",
    "[::-1]",
    "[3:0:-1]",
    "[1:3:1]",
    "[None:2]",
    "[1:None]",
    "[None:None:None]",
    "[None::-1]",
    "[True:2]",
    "[int32(1):uint8(2)]",
];

// --- load: runtime strategies ---------------------------------------------

#[test]
fn load_sequence_cells_raise_through_an_invoke() {
    // A zero step raises a catchable `ValueError` (#1566): every runtime
    // sequence slice is an `invoke`, in every form.
    for (decl, base, rt) in [
        ("str s = \"héllo\"", "s", "zap_str_slice"),
        ("bytes s = b\"hello\"", "s", "zap_bytes_slice"),
        ("auto s = bytearray(b\"hello\")", "s", "zap_bytearray_slice"),
        ("list[int64] s = [1, 2, 3]", "s", "zap_list_slice"),
        ("list[str] s = [\"a\", \"b\"]", "s", "zap_list_slice"),
        (
            "tuple[int64] s = tuple[int64]([1, 2, 3])",
            "s",
            "zap_list_slice",
        ),
    ] {
        for form in FORMS {
            let src = main_of(decl, &format!("print(len({base}{form}))"));
            assert_call(&src, rt, true);
        }
    }
}

#[test]
fn load_array_unit_slice_is_the_fast_view() {
    // A 1-D slice with no step, a literal `1` or a literal `None` step is the
    // contiguous `zap_array_slice` (no zero-step check, a plain call).
    for form in [
        "[1:3]",
        "[1:]",
        "[:2]",
        "[:]",
        "[-2:]",
        "[1:3:1]",
        "[None:2]",
        "[1:3:None]",
    ] {
        let src = main_of(
            "auto a = array[f64]([1.0, 2.0, 3.0])",
            &format!("print(len(a{form}))"),
        );
        assert_call(&src, "zap_array_slice", false);
        let got = calls(func(&lower_ok(&src), "main"));
        assert!(
            !got.iter().any(|(c, _)| c == "zap_array_slice_axis"),
            "{form}: {got:?}"
        );
    }
}

#[test]
fn load_array_stepped_or_nd_slice_is_the_axis_view() {
    for (decl, form) in [
        ("auto a = array[f64]([1.0, 2.0, 3.0])", "[::2]"),
        ("auto a = array[f64]([1.0, 2.0, 3.0])", "[::-1]"),
        ("auto a = array[f64]([1.0, 2.0, 3.0])", "[None::-1]"),
        ("auto a = array[i64]([[1, 2], [3, 4]])", "[1:]"),
        ("auto a = array[i64]([[1, 2], [3, 4]])", "[None:1]"),
    ] {
        let src = main_of(decl, &format!("print(len(a{form}))"));
        assert_call(&src, "zap_array_slice_axis", true);
    }
}

#[test]
fn load_slice_result_keeps_the_container_type() {
    // The relabelled variadic tuple and the list copy keep their element
    // kind: a further index reads the element directly.
    for (decl, body, rt) in [
        (
            "tuple[int64] vt = tuple[int64]([1, 2, 3])",
            "print(vt[1:][0])",
            "zap_list_get_i64",
        ),
        (
            "list[str] xs = [\"a\", \"b\"]",
            "print(xs[1:][0])",
            "zap_list_get_ptr",
        ),
        ("str s = \"abc\"", "print(s[1:][0])", "zap_str_index"),
    ] {
        assert_call(&main_of(decl, body), rt, true);
    }
}

// --- literal None bounds (#2661) -------------------------------------------

/// Every `(lo, hi, step)` argument triple the runtime slice call received.
fn seq_slice_flags(src: &str, rt: &str) -> Vec<String> {
    let m = lower_ok(src);
    let f = func(&m, "main");
    let mut consts = std::collections::HashMap::new();
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            match inst {
                Inst::IConst { dest, val } => {
                    consts.insert(*dest, *val);
                }
                Inst::Invoke { func, args, .. } | Inst::Call { func, args, .. } if func == rt => {
                    // The last three arguments are the present-flags.
                    let n = args.len();
                    let flags: Vec<String> = args[n - 3..]
                        .iter()
                        .map(|a| consts.get(a).map_or("?".to_string(), |v| v.to_string()))
                        .collect();
                    out.push(flags.join(","));
                }
                _ => {}
            }
        }
    }
    out
}

#[test]
fn a_literal_none_bound_is_an_omitted_bound() {
    for (form, flags) in [
        ("[None:2]", "0,1,0"),
        ("[1:None]", "1,0,0"),
        ("[1:2:None]", "1,1,0"),
        ("[None:None:None]", "0,0,0"),
        ("[None::-1]", "0,0,1"),
        ("[:]", "0,0,0"),
        ("[1:2:3]", "1,1,1"),
    ] {
        for (decl, rt) in [
            ("str s = \"abc\"", "zap_str_slice"),
            ("list[int64] s = [1, 2]", "zap_list_slice"),
        ] {
            let src = main_of(decl, &format!("print(len(s{form}))"));
            assert_eq!(
                seq_slice_flags(&src, rt),
                vec![flags.to_string()],
                "{decl} {form}"
            );
        }
    }
}

// --- load: fixed tuples ------------------------------------------------------

/// The source field indices a fixed tuple's slice reads, in result order.
fn tuple_slice_reads(src: &str) -> Vec<u32> {
    let m = lower_ok(src);
    let f = func(&m, "main");
    let mut out = Vec::new();
    let mut seen_new = 0;
    for b in &f.blocks {
        for inst in &b.insts {
            match inst {
                // The literal `(..)` is the first StructNew; the slice's
                // result is the second.
                Inst::StructNew { .. } => seen_new += 1,
                Inst::FieldGet { idx, .. } if seen_new == 2 => out.push(*idx),
                _ => {}
            }
        }
    }
    out
}

#[test]
fn tuple_slice_reads_the_selected_fields() {
    let decl = "auto t = (1, \"a\", 2.5, 4)";
    for (form, want) in [
        ("[1:3]", vec![1, 2]),
        ("[::-1]", vec![3, 2, 1, 0]),
        ("[::2]", vec![0, 2]),
        ("[-2:]", vec![2, 3]),
        ("[5:]", vec![]),
        ("[None:None:-2]", vec![3, 1]),
        ("[3:0:-1]", vec![3, 2, 1]),
        ("[-100:100]", vec![0, 1, 2, 3]),
        ("[+1:-1]", vec![1, 2]),
    ] {
        let src = main_of(decl, &format!("auto r = t{form}\nprint(len(r))"));
        assert_eq!(tuple_slice_reads(&src), want, "t{form}");
    }
}

#[test]
fn tuple_slice_needs_constant_bounds_and_a_nonzero_step() {
    let e = assert_err(
        &main_of("auto t = (1, 2)\nint64 k = 1", "print(t[k:])"),
        &["compile-time-constant"],
    );
    assert!(e.span.is_some(), "{e:?}");
    assert_err(
        &main_of("auto t = (1, 2)", "print(t[::0])"),
        &["slice step cannot be zero"],
    );
}

// --- load: views -------------------------------------------------------------

#[test]
fn view_unit_slices_are_sub_views() {
    for (decl, off, len) in [
        (
            "str b = \"héllo\"\nstrview v = b.view()",
            "zap_strview_sub_off",
            "zap_strview_sub_len",
        ),
        (
            "bytes b = b\"hello\"\nbytesview v = b.view()",
            "zap_bytesview_sub_off",
            "zap_bytesview_sub_len",
        ),
    ] {
        for form in [
            "[1:3]", "[1:]", "[:2]", "[:]", "[-2:]", "[1:3:1]", "[None:2]", "[1:None]",
        ] {
            let src = main_of(decl, &format!("auto w = v{form}\nprint(len(w))"));
            assert_call(&src, off, false);
            assert_call(&src, len, false);
        }
    }
}

#[test]
fn view_slice_emits_what_view_method_emits() {
    // `v[lo:hi]` is `v.view(lo, hi)`: the same runtime calls in the same
    // order (the slice is a second front end to the existing sub-view).
    for (decl, a, b) in [
        (
            "str b = \"héllo\"\nstrview v = b.view()",
            "auto w = v[1:3]",
            "auto w = v.view(1, 3)",
        ),
        (
            "bytes b = b\"hello\"\nbytesview v = b.view()",
            "auto w = v[1:]",
            "auto w = v.view(1)",
        ),
    ] {
        let ca = calls(func(&lower_ok(&main_of(decl, a)), "main"));
        let cb = calls(func(&lower_ok(&main_of(decl, b)), "main"));
        assert_eq!(ca, cb, "{a} vs {b}");
    }
}

#[test]
fn stepped_view_slice_copies_out() {
    // A located error until #2670; now an owned copy through an invoke.
    for (decl, rt) in [
        ("str b = \"abc\"\nstrview v = b.view()", "zap_strview_slice"),
        (
            "bytes b = b\"abc\"\nbytesview v = b.view()",
            "zap_bytesview_slice",
        ),
    ] {
        for form in ["[::2]", "[::-1]", "[None::-1]"] {
            assert_call(&main_of(decl, &format!("print(len(v{form}))")), rt, true);
        }
    }
}

// --- load: Reject cells ------------------------------------------------------

#[test]
fn load_reject_cells_are_located_errors() {
    for (decl, base, needles) in [
        (
            "Optional[str] o = \"abc\"",
            "o",
            &["possibly-None", "Optional[str]"][..],
        ),
        (
            "auto r = range(10)",
            "r",
            &["range", "not supported yet"][..],
        ),
        (
            "dict[str, int64] d = {\"a\": 1}",
            "d",
            &["cannot be sliced"][..],
        ),
        (
            "deque[int64] d = deque[int64]([1])",
            "d",
            &["cannot be sliced"][..],
        ),
        ("int64 d = 1", "d", &["cannot be sliced"][..]),
    ] {
        let src = main_of(decl, &format!("print({base}[1:])"));
        let e = assert_err(&src, needles);
        assert_eq!(
            e.span.map(|s| s.start as usize),
            Some(src.rfind(&format!("{base}[1:]")).unwrap()),
            "{e:?}"
        );
    }
}

#[test]
fn load_struct_reject_is_located() {
    let src =
        "struct P:\n    int64 x\n    def __getitem__(self, int64 i) -> int64:\n        return i\n\
               def main():\n    P p = P(1)\n    print(p[1:])\n";
    let e = assert_err(src, &["does not support slicing", "#1391"]);
    assert!(e.span.is_some(), "{e:?}");
}

#[test]
fn non_integer_bound_is_a_located_error_at_the_bound() {
    for (decl, base) in [
        ("str s = \"abc\"", "s"),
        ("list[int64] s = [1]", "s"),
        ("auto s = array[f64]([1.0])", "s"),
        ("str b = \"abc\"\nstrview s = b.view()", "s"),
    ] {
        for (bdecl, bty) in [("float64 bad = 0.5", "float64"), ("str bad = \"x\"", "str")] {
            let src = main_of(
                &format!("{decl}\n{bdecl}"),
                &format!("print(len({base}[bad:]))"),
            );
            let e = assert_err(&src, &["slice indices must be integers or None", bty]);
            assert_eq!(
                e.span.map(|s| s.start as usize),
                Some(src.rfind("bad").unwrap()),
                "{e:?}"
            );
        }
    }
}

// --- store -------------------------------------------------------------------

#[test]
fn store_list_splices_through_an_invoke() {
    // An extended-slice length mismatch raises a catchable ValueError.
    for form in FORMS {
        let src = main_of("list[int64] xs = [1, 2, 3]", &format!("xs{form} = [4, 5]"));
        assert_call(&src, "zap_list_set_slice", true);
    }
}

#[test]
fn store_literal_none_bound_is_omitted() {
    let src = main_of("list[int64] xs = [1, 2, 3]", "xs[None:1] = [4]");
    assert_eq!(seq_slice_flags(&src, "zap_list_set_slice"), vec!["0,1,0"]);
}

#[test]
fn store_reject_cells_are_located_errors() {
    for (decl, base, needles) in [
        ("str s = \"abc\"", "s", &["immutable", "str"][..]),
        (
            "tuple[int64] s = tuple[int64]([1])",
            "s",
            &["immutable"][..],
        ),
        (
            "auto s = bytearray(b\"abc\")",
            "s",
            &["not supported yet", "bytearray"][..],
        ),
        (
            "auto s = array[f64]([1.0])",
            "s",
            &["not supported yet"][..],
        ),
        (
            "deque[int64] s = deque[int64]([1])",
            "s",
            &["does not support slice assignment"][..],
        ),
        ("Optional[list[int64]] s = [1]", "s", &["possibly-None"][..]),
    ] {
        let src = main_of(decl, &format!("{base}[0:1] = [1]"));
        let e = assert_err(&src, needles);
        assert!(e.span.is_some(), "{e:?}");
    }
}

#[test]
fn store_non_integer_bound_is_a_located_error() {
    let src = main_of(
        "list[int64] xs = [1, 2]\nfloat64 bad = 0.5",
        "xs[bad:] = [1]",
    );
    let e = assert_err(&src, &["slice indices must be integers or None"]);
    assert!(e.span.is_some(), "{e:?}");
}
