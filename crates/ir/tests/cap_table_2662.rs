//! Range slicing and rendering, as lowering reads them (epic #2645): the
//! slice-load row's `RangeSub` cell (#2662) and the `range` render path
//! (#2692).
//!
//! These pin the LOWERED code: `r[lo:hi:step]` calls `zap_range_slice` as an
//! `invoke` (a zero step is a catchable ValueError, a result bound outside
//! int64 an OverflowError) with the same argument layout and present-flags as
//! every other sequence slice, the result is a `range` that every range row
//! reads, and `print` / `str` / `repr` / `ascii` / an f-string / a container
//! element render a range through `zap_range_repr`. The grid is pinned in
//! `crates/sema_types/src/cap/tests.rs`, the front end in
//! `crates/sema/tests/cap_table_2662.rs`, the runtime arithmetic against
//! CPython in `crates/codegen/tests/zapbisect_test.c`, and runtime output by
//! the `cap_range_fancy_2662` golden.

use zapc_ir::{lower_module, Func, Inst, Module, Ty};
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

/// How many times `main` calls `want`, as an `invoke` when `invoke`.
#[track_caller]
fn count_calls(src: &str, want: &str, invoke: bool) -> usize {
    let m = lower_ok(src);
    calls(func(&m, "main"))
        .iter()
        .filter(|(c, i)| c == want && *i == invoke)
        .count()
}

#[track_caller]
fn assert_call(src: &str, want: &str, invoke: bool) {
    assert!(
        count_calls(src, want, invoke) > 0,
        "expected {} to {want}\n{src}",
        if invoke { "an invoke" } else { "a plain call" }
    );
}

/// The `(args, present-flags)` of each `zap_range_slice` call in `main`, with
/// constant arguments shown by value and others as `?`.
fn range_slice_args(src: &str) -> Vec<Vec<String>> {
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
                    if func == "zap_range_slice" =>
                {
                    assert_eq!(args.len(), 7, "(range, lo, hi, step, has x3): {args:?}");
                    out.push(
                        args[1..]
                            .iter()
                            .map(|a| consts.get(a).map_or("?".to_string(), |v| v.to_string()))
                            .collect(),
                    );
                }
                _ => {}
            }
        }
    }
    out
}

const R: &str = "auto r = range(0, 20, 2)";

// --- r[lo:hi:step] (#2662) ----------------------------------------------------

#[test]
fn range_slice_is_a_raising_runtime_call() {
    for form in [
        "[1:4]",
        "[::-1]",
        "[2:]",
        "[:3]",
        "[::2]",
        "[-3:-1]",
        "[None:None:None]",
        "[::0]",
        "[100:]",
        "[-100:100:3]",
    ] {
        let src = main_of(R, &format!("print(len(r{form}))"));
        assert_eq!(count_calls(&src, "zap_range_slice", true), 1, "{form}");
        assert_eq!(count_calls(&src, "zap_range_slice", false), 0, "{form}");
    }
}

#[test]
fn range_slice_passes_bounds_and_present_flags_like_every_sequence_slice() {
    let cases = [
        ("[1:4]", ["1", "4", "0", "1", "1", "0"]),
        // A negative literal is a negation (not a constant): `?`.
        ("[::-1]", ["0", "0", "?", "0", "0", "1"]),
        ("[2:]", ["2", "0", "0", "1", "0", "0"]),
        ("[:3]", ["0", "3", "0", "0", "1", "0"]),
        // A literal `None` bound is an omitted one (#2661).
        ("[None:3:None]", ["0", "3", "0", "0", "1", "0"]),
        ("[-3:-1:2]", ["?", "?", "2", "1", "1", "1"]),
        // A zero step is passed through: the runtime raises ValueError.
        ("[::0]", ["0", "0", "0", "0", "0", "1"]),
    ];
    for (form, want) in cases {
        let got = range_slice_args(&main_of(R, &format!("print(len(r{form}))")));
        assert_eq!(got.len(), 1, "{form}: {got:?}");
        assert_eq!(got[0], want, "{form}");
    }
    // Dynamic bounds are passed as values with their flags set.
    let got = range_slice_args(&main_of(
        &format!("{R}\nint64 lo = 1\nint64 st = -2"),
        "print(len(r[lo::st]))",
    ));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0][3..], ["1", "0", "1"], "{got:?}");
}

#[test]
fn range_slice_result_is_a_range_every_range_row_reads() {
    let src = main_of(
        R,
        "range s = r[1:][::2]\nprint(len(s), s[0], s[-1], 4 in s)\nfor x in s:\n    print(x)",
    );
    let m = lower_ok(&src);
    let f = func(&m, "main");
    let c = calls(f);
    // A slice of a slice: two range slices, then the range rows on the result.
    assert_eq!(
        c.iter().filter(|(n, _)| n == "zap_range_slice").count(),
        2,
        "{c:?}"
    );
    for rt in ["zap_range_len", "zap_range_get", "zap_range_contains"] {
        assert!(c.iter().any(|(n, _)| n == rt), "{rt}: {c:?}");
    }
    // Every slice result is typed `range` in ZIR.
    let mut range_results = 0;
    for b in &f.blocks {
        for inst in &b.insts {
            if let Inst::Invoke {
                func,
                dest: Some(d),
                ..
            } = inst
            {
                if func == "zap_range_slice" {
                    assert_eq!(f.value_ty(*d), Ty::Range);
                    range_results += 1;
                }
            }
        }
    }
    assert_eq!(range_results, 2);
}

#[test]
fn range_slice_of_a_range_expression_and_a_parameter() {
    assert_call(
        &main_of("", "print(len(range(10)[2:8:2]))"),
        "zap_range_slice",
        true,
    );
    let src = "def tail(range r) -> range:\n    return r[1:]\n\n\
               def main():\n    print(len(tail(range(5))))\n";
    let m = lower_ok(src);
    assert!(calls(func(&m, "tail"))
        .iter()
        .any(|(c, _)| c == "zap_range_slice"));
}

#[test]
fn range_slice_store_and_del_stay_located_errors() {
    for (body, needles) in [
        (
            "r[1:2] = r",
            &["range", "immutable", "slice assignment"][..],
        ),
        ("del r[1:2]", &["range", "immutable", "slice deletion"][..]),
    ] {
        let e = lower_err(&main_of(R, body));
        for n in needles {
            assert!(e.message.contains(n), "{n}: {e:?}");
        }
        assert!(e.span.is_some(), "{e:?}");
    }
}

// --- rendering a range (#2692) -----------------------------------------------

#[test]
fn every_render_path_uses_zap_range_repr() {
    for body in [
        "print(r)",
        "print(str(r))",
        "print(repr(r))",
        "print(ascii(r))",
        "print(f\"{r}\")",
        "print(f\"{r[::-1]} {r}\")",
        "print(r[1:4])",
        "print(\"x\", r, 1)",
        "str s = str(r)\nprint(s)",
    ] {
        let src = main_of(R, body);
        assert!(
            count_calls(&src, "zap_range_repr", false) >= 1,
            "{body}: expected a plain zap_range_repr call"
        );
        assert_eq!(count_calls(&src, "zap_range_repr", true), 0, "{body}");
    }
}

#[test]
fn print_of_a_range_never_passes_the_raw_pointer() {
    // Before #2692 `print(r)` handed the range pointer to `Inst::Print`,
    // which codegen treats as an integer.
    let m = lower_ok(&main_of(R, "print(r)"));
    let f = func(&m, "main");
    for b in &f.blocks {
        for inst in &b.insts {
            if let Inst::Print { args } = inst {
                for a in args {
                    assert_ne!(f.value_ty(*a), Ty::Range, "a raw range reached Print");
                }
            }
        }
    }
}

#[test]
fn a_range_inside_a_container_renders() {
    for (decl, body) in [
        ("list[range] ls = [range(3), range(1, 9, 2)]", "print(ls)"),
        ("auto t = (range(3), 1)", "print(t)"),
        ("dict[str, range] d = {\"a\": range(2)}", "print(d)"),
    ] {
        let m = lower_ok(&main_of(decl, body));
        let any = m
            .funcs
            .iter()
            .any(|f| calls(f).iter().any(|(c, _)| c == "zap_range_repr"));
        assert!(any, "{decl}: no zap_range_repr in any function");
    }
}
