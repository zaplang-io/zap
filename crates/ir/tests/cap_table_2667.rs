//! Lowering's side of #2667 (`x in <array>`), #2672 / #2699 (fixed-tuple
//! constant slice bounds and indexes), #2679 (the byte-probe range check) and
//! #2700 (bytes-like subsequence probes), epic #2645.
//!
//! Host-side checks (no LLVM, no sema): the runtime entry point each cell
//! emits, whether it can raise (an `invoke` inside a `try`), and the fields a
//! folded tuple constant selects. The front end is pinned by
//! `crates/sema/tests/cap_table_2667.rs`; the printed values by the
//! `cap_membership_2667` golden on CI.

use zapc_ir::{lower_module, Func, Inst, Module};
use zapc_syntax::parser::parse_str;

fn parse(src: &str) -> zapc_syntax::ast::Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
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

fn callees(src: &str) -> Vec<String> {
    let m = lower_ok(src);
    calls(func(&m, "main"))
        .into_iter()
        .map(|(c, _)| c)
        .collect()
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

/// `body` inside a `try` that catches `ValueError`, so a raising runtime call
/// is an `invoke`.
fn in_try(decls: &str, body: &str) -> String {
    let mut s = String::from("def main():\n");
    for line in decls.lines() {
        s.push_str("    ");
        s.push_str(line);
        s.push('\n');
    }
    s.push_str("    try:\n");
    for line in body.lines() {
        s.push_str("        ");
        s.push_str(line);
        s.push('\n');
    }
    s.push_str("    except ValueError:\n        print(\"ve\")\n");
    s
}

/// The integer constant arguments of every call to `callee` in `main`, one
/// vector per call site (`None` for a non-constant argument).
fn const_args(src: &str, callee: &str) -> Vec<Vec<Option<i64>>> {
    let m = lower_ok(src);
    let f = func(&m, "main");
    let mut consts = std::collections::HashMap::new();
    for b in &f.blocks {
        for inst in &b.insts {
            if let Inst::IConst { dest, val, .. } = inst {
                consts.insert(*dest, *val);
            }
        }
    }
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            let (func, args) = match inst {
                Inst::Call { func, args, .. } | Inst::Invoke { func, args, .. } => (func, args),
                _ => continue,
            };
            if func == callee {
                out.push(args.iter().map(|a| consts.get(a).copied()).collect());
            }
        }
    }
    out
}

// --- #2667: x in <array> ---------------------------------------------------------

const ARRAY_CONTAINS: &str = "zap_array_contains";

/// Probe-kind argument of `zap_array_contains` (the second argument): 0 a
/// signed integer (or `bool`), 1 a `uint64`, 2 a float.
#[test]
fn in_array_is_one_runtime_scan_with_the_probe_kind() {
    for (decl, probe, kind) in [
        ("array[i64] a = array[i64]([1, 2])", "2", 0),
        ("array[i64] a = array[i64]([1, 2])", "int8(2)", 0),
        ("array[i64] a = array[i64]([1, 2])", "int32(-2)", 0),
        ("array[i64] a = array[i64]([1, 2])", "uint8(2)", 0),
        ("array[i64] a = array[i64]([1, 2])", "uint32(2)", 0),
        ("array[i64] a = array[i64]([1, 2])", "uint64(2)", 1),
        ("array[i64] a = array[i64]([1, 2])", "True", 0),
        ("array[i64] a = array[i64]([1, 2])", "2.5", 2),
        ("array[i64] a = array[i64]([1, 2])", "float32(2.5)", 2),
        ("array[f64] a = array[f64]([1.0])", "1", 0),
        ("array[f64] a = array[f64]([1.0])", "1.0", 2),
        ("array[u64] a = array[u64]([1])", "uint64(1)", 1),
        ("array[bool] a = array[bool]([True])", "True", 0),
        ("auto a = array[i64]([1, 2, 3, 4]).reshape(2, 2)", "3", 0),
        ("auto a = array[i64]([1, 2, 3])[::2]", "3", 0),
    ] {
        for op in ["in", "not in"] {
            let src = main_of(decl, &format!("print({probe} {op} a)"));
            let sites = const_args(&src, ARRAY_CONTAINS);
            assert_eq!(sites.len(), 1, "{probe} {op} a: {sites:?}");
            assert_eq!(sites[0].len(), 4, "(a, kind, i, f): {sites:?}");
            assert_eq!(sites[0][1], Some(kind), "{probe} {op} a: {sites:?}");
        }
    }
}

#[test]
fn in_array_never_raises() {
    let src = in_try("array[f64] a = array[f64]([1.0])", "print(1.0 in a)");
    let m = lower_ok(&src);
    let c = calls(func(&m, "main"));
    assert!(
        c.iter().any(|(f, inv)| f == ARRAY_CONTAINS && !inv),
        "zap_array_contains is a plain call: {c:?}"
    );
}

#[test]
fn in_array_rejects_a_non_real_probe() {
    for (decl, probe, needle) in [
        (
            "array[f64] a = array[f64]([1.0])\narray[f64] b = array[f64]([1.0])",
            "b",
            "a == b",
        ),
        ("array[f64] a = array[f64]([1.0])", "\"x\"", "'in <array>'"),
        (
            "array[f64] a = array[f64]([1.0])",
            "complex(1.0, 0.0)",
            "'in <array>'",
        ),
    ] {
        let src = main_of(decl, &format!("print({probe} in a)"));
        let e = lower_err(&src);
        assert!(e.message.contains(needle), "{probe}: {}", e.message);
        assert!(!e.message.contains("not supported yet"), "{}", e.message);
    }
}

// --- #2679: the byte-probe range check --------------------------------------------

const BYTE_CHECK: &str = "zap_byte_probe_check";

const BYTE_CONTAINERS: [&str; 3] = [
    "bytes c = b\"ab\"",
    "bytearray c = bytearray(b\"ab\")",
    "bytes raw = b\"ab\"\nbytesview c = raw.view()",
];

#[test]
fn a_wide_integer_byte_probe_is_range_checked_and_can_raise() {
    for decl in BYTE_CONTAINERS {
        for probe in [
            "256",
            "-1",
            "n",
            "int8(-1)",
            "int16(300)",
            "int32(97)",
            "uint16(300)",
            "uint32(97)",
            "uint64(97)",
        ] {
            for op in ["in", "not in"] {
                let src = in_try(
                    &format!("{decl}\nint64 n = 97"),
                    &format!("print({probe} {op} c)"),
                );
                let m = lower_ok(&src);
                let c = calls(func(&m, "main"));
                assert!(
                    c.iter().any(|(f, inv)| f == BYTE_CHECK && *inv),
                    "{decl} / {probe} {op} c: the check must be an invoke: {c:?}"
                );
            }
        }
    }
}

#[test]
fn a_uint8_or_bool_byte_probe_needs_no_check() {
    for decl in BYTE_CONTAINERS {
        for probe in ["uint8(255)", "True", "False"] {
            let src = main_of(decl, &format!("print({probe} in c)"));
            assert!(
                !callees(&src).iter().any(|f| f == BYTE_CHECK),
                "{decl} / {probe}: always in range"
            );
        }
    }
}

#[test]
fn a_subsequence_probe_needs_no_check() {
    for decl in BYTE_CONTAINERS {
        let src = main_of(decl, "print(b\"a\" in c)");
        assert!(!callees(&src).iter().any(|f| f == BYTE_CHECK), "{decl}");
    }
}

#[test]
fn the_check_runs_before_the_scan() {
    // The check must raise even on an empty container, so it cannot be inside
    // the scan loop: it precedes every read of the container.
    for (decl, read) in [
        ("bytes c = b\"\"", "zap_str_len"),
        ("bytearray c = bytearray(b\"\")", "zap_bytearray_len"),
        (
            "bytes raw = b\"\"\nbytesview c = raw.view()",
            "zap_bytesview_has_byte",
        ),
    ] {
        let src = main_of(&format!("{decl}\nint64 n = 256"), "print(n in c)");
        let got = callees(&src);
        let check = got.iter().position(|f| f == BYTE_CHECK);
        let scan = got.iter().rposition(|f| f == read);
        assert!(
            matches!((check, scan), (Some(c), Some(s)) if c < s),
            "{decl}: {got:?}"
        );
    }
}

// --- #2700: bytes-like subsequence and bool probes ---------------------------------

#[test]
fn bytes_in_bytes_is_unchanged() {
    let src = main_of("bytes c = b\"ab\"", "print(b\"a\" in c)");
    assert!(callees(&src).iter().any(|f| f == "zap_str_contains"));
}

#[test]
fn every_bytes_like_pair_is_a_subsequence_search() {
    let decls = "bytes b = b\"ab\"\nbytearray ba = bytearray(b\"ab\")\n\
                 bytes raw = b\"ab\"\nbytesview v = raw.view()";
    for (probe, container) in [
        ("ba", "b"),
        ("v", "b"),
        ("b", "ba"),
        ("ba", "ba"),
        ("v", "ba"),
        ("ba", "v"),
        ("b", "v"),
        ("v", "v"),
    ] {
        for op in ["in", "not in"] {
            let src = main_of(decls, &format!("print({probe} {op} {container})"));
            let got = callees(&src);
            assert!(
                got.iter().any(|f| f == "zap_strview_contains"),
                "{probe} {op} {container}: {got:?}"
            );
            // A bytearray side is read through a `bytes` snapshot.
            let snapshots = got
                .iter()
                .filter(|f| *f == "zap_bytearray_to_bytes")
                .count();
            let want = [probe, container].iter().filter(|s| **s == "ba").count();
            assert_eq!(snapshots, want, "{probe} {op} {container}: {got:?}");
        }
    }
}

#[test]
fn a_bool_byte_probe_is_a_byte_value_scan() {
    for (decl, read) in [
        ("bytes c = b\"\\x01\"", "zap_bytes_index"),
        ("bytearray c = bytearray(b\"\\x01\")", "zap_bytearray_len"),
        (
            "bytes raw = b\"\\x01\"\nbytesview c = raw.view()",
            "zap_bytesview_has_byte",
        ),
    ] {
        let src = main_of(decl, "print(True in c)");
        assert!(callees(&src).iter().any(|f| f == read), "{decl}");
    }
}

#[test]
fn a_non_byte_probe_is_still_a_lowering_error() {
    for decl in BYTE_CONTAINERS {
        let e = lower_err(&main_of(decl, "print(1.5 in c)"));
        assert!(e.message.contains("'in <"), "{decl}: {}", e.message);
        assert!(e.message.contains("found float64"), "{decl}: {}", e.message);
    }
}

// --- #2672 / #2699: folded tuple constants ------------------------------------------

/// The source field indices read to build the value of `expr` (the literal
/// tuple is the first StructNew; a slice result is the second).
fn tuple_reads(src: &str, after_new: usize) -> Vec<u32> {
    let m = lower_ok(src);
    let f = func(&m, "main");
    let mut out = Vec::new();
    let mut seen_new = 0;
    for b in &f.blocks {
        for inst in &b.insts {
            match inst {
                Inst::StructNew { .. } => seen_new += 1,
                Inst::FieldGet { idx, .. } if seen_new == after_new => out.push(*idx),
                _ => {}
            }
        }
    }
    out
}

const T4: &str = "auto t = (1, \"a\", 2.5, 4)";

#[test]
fn tuple_slice_folded_bounds_select_the_python_fields() {
    for (form, want) in [
        ("[True:]", vec![1, 2, 3]),
        ("[False:]", vec![0, 1, 2, 3]),
        ("[:True]", vec![0]),
        ("[1 + 1:]", vec![2, 3]),
        ("[7 // 2:]", vec![3]),
        ("[-7 // 2:]", vec![0, 1, 2, 3]),
        ("[-7 % 3:]", vec![2, 3]),
        ("[2 ** 1:]", vec![2, 3]),
        ("[len(t) - 1:]", vec![3]),
        ("[-len(t):]", vec![0, 1, 2, 3]),
        ("[::-(1 + 1)]", vec![3, 1]),
        ("[::len(t) - 2]", vec![0, 2]),
        ("[len(t) // 2:len(t)]", vec![2, 3]),
    ] {
        let src = main_of(T4, &format!("auto r = t{form}\nprint(len(r))"));
        assert_eq!(tuple_reads(&src, 2), want, "t{form}");
    }
}

#[test]
fn tuple_index_folded_constants_read_one_field() {
    for (index, want) in [
        ("-1", 3),
        ("-4", 0),
        ("True", 1),
        ("False", 0),
        ("1 + 1", 2),
        ("len(t) - 1", 3),
        ("-len(t)", 0),
        ("2 ** 1", 2),
        ("7 % 4", 3),
    ] {
        let src = main_of(T4, &format!("auto r = t[{index}]\nprint(r)"));
        assert_eq!(tuple_reads(&src, 1), vec![want], "t[{index}]");
    }
}

#[test]
fn tuple_non_constant_or_out_of_range_is_a_located_error() {
    for (body, needle) in [
        ("print(t[k])", "compile-time-constant"),
        ("print(t[k:])", "compile-time-constant"),
        ("print(t[1 // 0])", "compile-time-constant"),
        ("print(t[4])", "out of range"),
        ("print(t[-5])", "out of range"),
        ("print(t[len(t)])", "out of range"),
        ("print(t[::1 - 1])", "slice step cannot be zero"),
    ] {
        let e = lower_err(&main_of(&format!("{T4}\nint64 k = 1"), body));
        assert!(e.message.contains(needle), "{body}: {}", e.message);
    }
}
