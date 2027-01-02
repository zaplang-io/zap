//! The capability table's mutation rows for the byte and list sequences, as
//! lowering reads them (epic #2645): `del b[i]` on a bytearray (#2669),
//! slice assignment into a bytearray (#2671) and `del c[lo:hi:step]` on a
//! list or bytearray (#2683), and the numeric-array region stores (#2671,
//! #2682, #2685).
//!
//! These pin the LOWERED code: the runtime entry point each `Lower` cell
//! calls, that every raising call is an `invoke` (a `try` must catch its
//! `IndexError` / `ValueError`), the right-hand-side kind a bytearray splice
//! passes, the present-flags of the bounds, and that the `Reject` cells are
//! located errors. The grid is pinned in `crates/sema_types/src/cap/tests.rs`,
//! the front end in `crates/sema/tests/cap_table_2669.rs`, and runtime values
//! by the `cap_mutation_2669` golden.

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

/// The bound present-flags of each call to `rt` in `main`.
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

/// The right-hand-side kind (third argument) of each `zap_bytearray_set_slice`
/// call in `main`.
fn rhs_kinds(src: &str) -> Vec<i64> {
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
                Inst::Invoke { func, args, .. } | Inst::Call { func, args, .. }
                    if func == "zap_bytearray_set_slice" =>
                {
                    assert_eq!(args.len(), 9, "{args:?}");
                    out.push(*consts.get(&args[2]).expect("a constant kind"));
                }
                _ => {}
            }
        }
    }
    out
}

const BA: &str = "bytearray b = bytearray(b\"abcdef\")";

// --- del b[i] (#2669) --------------------------------------------------------

#[test]
fn bytearray_del_is_an_invoke_of_del_at() {
    for idx in [
        "0",
        "-1",
        "5",
        "-6",
        "100",
        "True",
        "uint8(1)",
        "int32(2)",
        "len(b) - 1",
    ] {
        assert_call(
            &main_of(BA, &format!("del b[{idx}]")),
            "zap_bytearray_del_at",
            true,
        );
    }
    // Inside a function taking the bytearray, and through a field.
    let src = "struct Box:\n    bytearray b\n\ndef drop(bytearray b, int64 i):\n    del b[i]\n\ndef main():\n    Box x = Box(bytearray(b\"ab\"))\n    del x.b[0]\n    drop(x.b, 0)\n";
    // `throwing_call` emits a plain call where no handler is live (`drop`).
    let m = lower_ok(src);
    for f in ["main", "drop"] {
        assert!(
            calls(func(&m, f))
                .iter()
                .any(|(c, _)| c == "zap_bytearray_del_at"),
            "{f}: {:?}",
            calls(func(&m, f))
        );
    }
}

#[test]
fn bytearray_del_non_integer_index_is_a_located_error() {
    for idx in ["\"k\"", "0.5", "b\"x\""] {
        let e = assert_err(
            &main_of(BA, &format!("del b[{idx}]")),
            &["indices must be integers"],
        );
        assert!(e.span.is_some(), "{e:?}");
    }
}

// --- b[lo:hi:step] = ys (#2671) ----------------------------------------------

#[test]
fn bytearray_slice_store_passes_the_rhs_kind() {
    for (rhs, kind) in [
        ("b\"XY\"", 0),
        ("bytes(b)", 0),
        ("bytearray(b\"XY\")", 1),
        ("b", 1),
        ("b[1:3]", 1),
        ("[1, 2]", 2),
        ("[]", 2),
        ("list(b)", 2),
    ] {
        let src = main_of(BA, &format!("b[1:3] = {rhs}"));
        assert_call(&src, "zap_bytearray_set_slice", true);
        assert_eq!(rhs_kinds(&src), vec![kind], "{rhs}");
    }
    let src = main_of(&format!("{BA}\nlist[int32] ns = [int32(1)]"), "b[0:1] = ns");
    assert_eq!(rhs_kinds(&src), vec![2]);
}

#[test]
fn bytearray_slice_store_bound_flags() {
    for (form, flags) in [
        ("[1:3]", "1,1,0"),
        ("[1:]", "1,0,0"),
        ("[:2]", "0,1,0"),
        ("[:]", "0,0,0"),
        ("[::2]", "0,0,1"),
        ("[::-1]", "0,0,1"),
        ("[4:0:-2]", "1,1,1"),
        ("[None:2]", "0,1,0"),
        ("[1:None:None]", "1,0,0"),
    ] {
        let src = main_of(BA, &format!("b{form} = b\"\""));
        assert_eq!(
            seq_slice_flags(&src, "zap_bytearray_set_slice"),
            vec![flags],
            "{form}"
        );
    }
}

#[test]
fn bytearray_slice_store_in_a_chain_and_in_a_try() {
    let src = main_of(
        BA,
        "try:\n    b[::2] = b\"1\"\nexcept ValueError as e:\n    print(e)",
    );
    assert_call(&src, "zap_bytearray_set_slice", true);
}

// --- del c[lo:hi:step] (#2683) -----------------------------------------------

#[test]
fn slice_del_calls_the_container_runtime() {
    for form in [
        "[1:3]",
        "[::2]",
        "[::-1]",
        "[:]",
        "[-2:]",
        "[None:None]",
        "[5:1]",
    ] {
        assert_call(
            &main_of(BA, &format!("del b{form}")),
            "zap_bytearray_del_slice",
            true,
        );
        assert_call(
            &main_of("list[int64] xs = [1, 2, 3]", &format!("del xs{form}")),
            "zap_list_del_slice",
            true,
        );
        assert_call(
            &main_of("list[str] xs = [\"a\"]", &format!("del xs{form}")),
            "zap_list_del_slice",
            true,
        );
    }
}

#[test]
fn slice_del_bound_flags() {
    for (form, flags) in [
        ("[1:3]", "1,1,0"),
        ("[1:]", "1,0,0"),
        ("[:]", "0,0,0"),
        ("[::2]", "0,0,1"),
        ("[None:2:None]", "0,1,0"),
    ] {
        let src = main_of("list[int64] xs = [1, 2, 3]", &format!("del xs{form}"));
        assert_eq!(
            seq_slice_flags(&src, "zap_list_del_slice"),
            vec![flags],
            "{form}"
        );
    }
}

#[test]
fn slice_del_reject_cells_are_located_errors() {
    for (decl, base, needles) in [
        ("str s = \"abc\"", "s", &["immutable", "slice deletion"][..]),
        (
            "bytes s = b\"abc\"",
            "s",
            &["immutable", "slice deletion"][..],
        ),
        (
            "tuple[int64] s = tuple[int64]([1])",
            "s",
            &["immutable"][..],
        ),
        ("auto s = (1, 2)", "s", &["immutable"][..]),
        ("auto s = range(3)", "s", &["immutable"][..]),
        (
            "deque[int64] s = deque[int64]([1])",
            "s",
            &["does not support slice deletion"][..],
        ),
        (
            "dict[int64, int64] s = {1: 1}",
            "s",
            &["does not support slice deletion"][..],
        ),
        (
            "auto s = array[f64]([1.0])",
            "s",
            &["does not support slice deletion"][..],
        ),
        ("Optional[list[int64]] s = [1]", "s", &["possibly-None"][..]),
    ] {
        let e = assert_err(&main_of(decl, &format!("del {base}[0:1]")), needles);
        assert!(e.span.is_some(), "{e:?}");
    }
    let e = assert_err(
        &main_of("list[int64] xs = [1]\nfloat64 bad = 0.5", "del xs[bad:]"),
        &["slice indices must be integers or None"],
    );
    assert!(e.span.is_some(), "{e:?}");
}

// --- unchanged neighbours ----------------------------------------------------

#[test]
fn list_mutation_cells_are_unchanged() {
    let xs = "list[int64] xs = [1, 2, 3]";
    assert_call(&main_of(xs, "del xs[0]"), "zap_list_del_at", true);
    assert_call(&main_of(xs, "xs[0:1] = [4]"), "zap_list_set_slice", true);
    assert_call(&main_of(BA, "b[0] = 1"), "zap_bytearray_set", true);
    assert_call(
        &main_of("deque[int64] q = deque[int64]([1])", "del q[0]"),
        "zap_deque_del",
        true,
    );
}

// --- array region stores (#2671, #2682, #2685) --------------------------------

/// Every runtime call in `main`, by name only.
fn main_calls(src: &str) -> Vec<String> {
    calls(func(&lower_ok(src), "main"))
        .into_iter()
        .map(|(c, _)| c)
        .collect()
}

#[test]
fn array_slice_store_writes_through_an_axis0_view() {
    let a = "auto a = array[i64]([1, 2, 3, 4])";
    for form in [
        "[1:3]", "[::2]", "[::-1]", "[:]", "[None:2]", "[4:0:-2]", "[100:]",
    ] {
        let src = main_of(a, &format!("a{form} = array[i64]([9])"));
        assert_call(&src, "zap_array_slice_axis", true);
        assert_call(&src, "zap_array_assign_array", true);
        // A scalar fill cannot raise: a plain call.
        let src = main_of(a, &format!("a{form} = 0"));
        assert_call(&src, "zap_array_assign_scalar", false);
    }
    for rhs in ["2.5", "True", "uint8(3)", "int32(-1)"] {
        assert_call(
            &main_of(a, &format!("a[0:2] = {rhs}")),
            "zap_array_assign_scalar",
            false,
        );
    }
    // Every dtype, and a rank-2 axis-0 window.
    for d in ["f64", "f32", "i32", "i8", "u8", "u64", "bool"] {
        let src = main_of(&format!("auto x = array[{d}]([1, 0])"), "x[0:1] = 1");
        assert_call(&src, "zap_array_assign_scalar", false);
    }
    let src = main_of(
        "auto m = array[i64]([[1, 2], [3, 4]])",
        "m[0:1] = array[i64]([5, 6])",
    );
    assert_call(&src, "zap_array_assign_array", true);
}

#[test]
fn array_slice_store_bound_flags() {
    for (form, flags) in [
        ("[1:3]", "1,1,0"),
        ("[:]", "0,0,0"),
        ("[::2]", "0,0,1"),
        ("[None:2:None]", "0,1,0"),
    ] {
        let src = main_of("auto a = array[i64]([1, 2, 3])", &format!("a{form} = 0"));
        assert_eq!(
            seq_slice_flags(&src, "zap_array_slice_axis"),
            vec![flags],
            "{form}"
        );
    }
}

#[test]
fn array_region_index_store_builds_the_read_view() {
    let m = "auto m = array[i64]([[1, 2, 3], [4, 5, 6]])";
    // A slice axis (#2682).
    let c = main_calls(&main_of(m, "m[:, 0] = array[i64]([7, 8])"));
    assert!(c.contains(&"zap_array_slice_axis".to_string()), "{c:?}");
    assert!(c.contains(&"zap_array_index_axis".to_string()), "{c:?}");
    assert!(c.contains(&"zap_array_assign_array".to_string()), "{c:?}");
    for stmt in [
        "m[0:1, 0] = 5",
        "m[1, ::2] = 0",
        "m[:, :] = 1",
        "m[:, 1:] = 2.5",
    ] {
        let c = main_calls(&main_of(m, stmt));
        assert!(
            c.contains(&"zap_array_assign_scalar".to_string()),
            "{stmt}: {c:?}"
        );
    }
    // A partial integer index: the row view (#2685).
    let c = main_calls(&main_of(m, "m[0] = array[i64]([7, 8, 9])"));
    assert!(c.contains(&"zap_array_row".to_string()), "{c:?}");
    assert!(c.contains(&"zap_array_assign_array".to_string()), "{c:?}");
    let c = main_calls(&main_of(
        "auto t = array[i64]([[[1, 2], [3, 4]], [[5, 6], [7, 8]]])",
        "t[0, 1] = 0",
    ));
    assert!(c.contains(&"zap_array_assign_scalar".to_string()), "{c:?}");
    // A full integer index keeps the single-slot store.
    let c = main_calls(&main_of(m, "m[1, 2] = 0"));
    assert!(c.iter().any(|f| f == "zap_array_set_i64"), "{c:?}");
    assert!(
        !c.iter().any(|f| f.starts_with("zap_array_assign")),
        "{c:?}"
    );
    let c = main_calls(&main_of("auto a = array[i64]([1])", "a[0] = 3"));
    assert!(c.iter().any(|f| f == "zap_array_set_i64"), "{c:?}");
}

#[test]
fn array_region_aug_assign_combines_and_writes_back() {
    let m = "auto m = array[i64]([[1, 2, 3], [4, 5, 6]])";
    for stmt in [
        "m[0] += 1",
        "m[:, 2] *= 2",
        "m[0, 1:] -= array[i64]([1, 1])",
    ] {
        let c = main_calls(&main_of(m, stmt));
        assert!(
            c.contains(&"zap_array_assign_array".to_string()),
            "{stmt}: {c:?}"
        );
    }
    // The scalar-slot read-modify-write is unchanged.
    let c = main_calls(&main_of(m, "m[1, 1] += 1"));
    assert!(c.iter().any(|f| f == "zap_array_get_i64"), "{c:?}");
    assert!(
        !c.iter().any(|f| f.starts_with("zap_array_assign")),
        "{c:?}"
    );
}

#[test]
fn array_region_chained_store() {
    let src = main_of(
        "auto m = array[i64]([[1, 2], [3, 4]])\nauto n = array[i64]([[0, 0], [0, 0]])",
        "m[0] = n[:, 1] = 3",
    );
    let c = main_calls(&src);
    assert_eq!(
        c.iter().filter(|f| *f == "zap_array_assign_scalar").count(),
        2,
        "{c:?}"
    );
}

#[test]
fn array_region_mixed_index_array_is_an_advanced_store() {
    // A located error until #2686; an advanced-selection store now
    // (`crates/ir/tests/cap_table_2686.rs` pins the rest).
    assert_call(
        &main_of(
            "auto m = array[i64]([[1, 2], [3, 4]])\nauto ix = array[i64]([0])",
            "m[ix, 0:1] = 5",
        ),
        "zap_array_fancy_assign_scalar",
        true,
    );
}

#[test]
fn array_slice_del_is_still_rejected() {
    let e = assert_err(
        &main_of("auto a = array[i64]([1, 2])", "del a[0:1]"),
        &["does not support slice deletion", "array"],
    );
    assert!(e.span.is_some(), "{e:?}");
}
