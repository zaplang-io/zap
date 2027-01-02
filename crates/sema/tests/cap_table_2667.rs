//! Membership and fixed-tuple constants on the capability table, as sema
//! reads it (epic #2645, decisions/lang/2667-array-in-tuple-constants.md):
//!
//! - #2667 `x in a` on a numeric `array`: NumPy's `(a == x).any()`, any rank.
//!   The probe is a real scalar (an integer, a float or a `bool`); an array,
//!   `complex`, `bigint` or non-numeric probe is ZAP4021.
//! - #2672 a fixed-tuple slice bound, and #2699 a fixed-tuple index, is any
//!   expression the shared constant folder (`cap::const_tuple_int`) folds:
//!   integer and `bool` literals, unary `-` / `+`, `+ - * // % **` over those,
//!   and `len(t)` of a fixed-tuple binding. Anything else is ZAP4051.
//! - #2679 an out-of-range byte probe is a runtime ValueError, so it is not a
//!   compile error (the value is pinned by the `cap_membership_2667` golden).
//! - #2700 every bytes-like container takes every bytes-like subsequence
//!   probe, and an integer or `bool` byte-value probe.
//!
//! The grid is pinned in `crates/sema_types/src/cap/tests.rs`, the lowered code
//! in `crates/ir/tests/cap_table_2667.rs`.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String, u32, u32)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(
        perrs.is_empty(),
        "unexpected parse errors: {perrs:?}\n{src}"
    );
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message, e.span.start, e.span.end))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.is_empty(),
        "expected no sema errors, got: {errs:?}\n{src}"
    );
}

/// Exactly one diagnostic, with `code`, located on the LAST occurrence of `at`
/// in the source, and a message containing every `needles` entry.
#[track_caller]
fn assert_one(src: &str, code: &str, at: &str, needles: &[&str]) {
    let errs = sema_errors(src);
    assert_eq!(
        errs.len(),
        1,
        "expected exactly one error, got: {errs:?}\n{src}"
    );
    let (c, msg, start, end) = &errs[0];
    assert_eq!(c, code, "wrong code: {msg}\n{src}");
    let want = src.rfind(at).expect("`at` text is in the source");
    assert_eq!(
        (*start as usize, *end as usize),
        (want, want + at.len()),
        "{code} should be located on `{at}`, got {start}..{end}: {msg}\n{src}"
    );
    for n in needles {
        assert!(msg.contains(n), "message should mention `{n}`: {msg}");
    }
    assert!(!msg.contains('$'), "a mangled name leaked into: {msg}");
}

/// Exactly one diagnostic with `code` (the location is not pinned).
#[track_caller]
fn assert_one_code(src: &str, code: &str, needles: &[&str]) {
    let errs = sema_errors(src);
    assert_eq!(
        errs.len(),
        1,
        "expected exactly one error, got: {errs:?}\n{src}"
    );
    assert_eq!(errs[0].0, code, "{errs:?}\n{src}");
    for n in needles {
        assert!(
            errs[0].1.contains(n),
            "message should mention `{n}`: {errs:?}"
        );
    }
}

/// A `main` with `decls` (one statement per line) followed by `body`.
fn prog(decls: &str, body: &str) -> String {
    let mut s = String::from("def main():\n");
    for line in decls.lines().chain(body.lines()) {
        s.push_str("    ");
        s.push_str(line);
        s.push('\n');
    }
    s
}

// --- #2667: x in <array> -------------------------------------------------------

/// Every array container form: each dtype family, rank 2, an empty array, a
/// slice view (its dtype decays), a mask (`a > 1`) and a reshaped array.
const ARRAYS: [&str; 10] = [
    "array[i64] a = array[i64]([1, 2, 3])",
    "array[f64] a = array[f64]([1.0, 2.5])",
    "array[f32] a = array[f32]([1.0, 2.5])",
    "array[i8] a = array[i8]([-1, 2])",
    "array[u8] a = array[u8]([0, 255])",
    "array[u64] a = array[u64]([1, 2])",
    "array[bool] a = array[bool]([True, False])",
    "array[i64] a = array[i64]([])",
    "auto a = array[i64]([1, 2, 3, 4]).reshape(2, 2)",
    "auto a = array[i64]([1, 2, 3])[1:]",
];

/// Every real scalar probe: untyped literals, each fixed width, floats, bool,
/// a runtime value and an expression.
const SCALAR_PROBES: [&str; 14] = [
    "2",
    "-1",
    "0",
    "2.5",
    "-0.0",
    "True",
    "False",
    "int8(2)",
    "uint8(255)",
    "uint64(1)",
    "int32(-3)",
    "float32(2.5)",
    "n",
    "n * 2 - 1",
];

#[test]
fn in_array_takes_every_real_scalar_probe() {
    for decl in ARRAYS {
        for p in SCALAR_PROBES {
            for op in ["in", "not in"] {
                assert_ok(&prog(
                    &format!("{decl}\nint64 n = 2"),
                    &format!("bool r = {p} {op} a\nprint(r)"),
                ));
            }
        }
    }
}

#[test]
fn in_array_is_a_bool_in_every_position() {
    let decl = "array[f64] a = array[f64]([1.0, 2.0])";
    for body in [
        "if 1.0 in a:\n    print(1)",
        "while 3 in a:\n    break",
        "print(2 in a and 3 not in a)",
        "auto r = not (1 in a)\nbool b = r",
        "print([1 in a, 2 in a])",
        // A chained comparison checks each link's container.
        "print(1 in a in [True])",
        "int64 k = 1 if 1 in a else 0",
    ] {
        assert_ok(&prog(decl, body));
    }
}

#[test]
fn in_array_rejects_a_non_real_probe_at_the_expression() {
    let decl = "array[f64] a = array[f64]([1.0, 2.0])\narray[f64] b = array[f64]([1.0])";
    for (probe, found) in [
        ("\"x\"", "str"),
        ("b", "array[f64]"),
        ("b[0:1]", "array"),
        ("[1.0]", "list["),
        ("complex(1.0, 0.0)", "complex"),
        ("99999999999999999999", "bigint"),
        ("\"ab\"[0]", "char"),
    ] {
        let expr = format!("{probe} in a");
        let src = prog(decl, &format!("print({expr})"));
        assert_one(&src, "ZAP4021", &expr, &["'in <array>'", found]);
        let expr = format!("{probe} not in a");
        let src = prog(decl, &format!("print({expr})"));
        assert_one(&src, "ZAP4021", &expr, &["'in <array>'", found]);
    }
    // An array probe names the element-wise alternative.
    let src = prog(decl, "print(b in a)");
    assert_one(&src, "ZAP4021", "b in a", &["a == b", "any("]);
}

#[test]
fn in_optional_array_is_still_zap4102() {
    let src = prog(
        "Optional[array[f64]] a = array[f64]([1.0])",
        "print(1.0 in a)",
    );
    assert_one(&src, "ZAP4102", "a", &["possibly-None"]);
}

#[test]
fn in_array_no_longer_mentions_not_supported_yet() {
    for decl in ARRAYS {
        let errs = sema_errors(&prog(decl, "print(1 in a)"));
        assert!(errs.is_empty(), "{decl}: {errs:?}");
    }
}

// --- #2679: out-of-range byte probes are runtime errors ------------------------

/// Every byte-like container, over a non-empty and an empty backing.
const BYTE_LIKES: [&str; 6] = [
    "bytes c = b\"ab\"",
    "bytes c = b\"\"",
    "bytearray c = bytearray(b\"ab\")",
    "bytearray c = bytearray(b\"\")",
    "bytes raw = b\"xaby\"\nbytesview c = raw.view(1, 3)",
    "bytes raw = b\"xaby\"\nbytesview c = raw.view(2, 2)",
];

#[test]
fn out_of_range_byte_probe_is_not_a_compile_error() {
    for decl in BYTE_LIKES {
        for p in [
            "256",
            "-1",
            "1000",
            "-9223372036854775807",
            "9223372036854775807",
            "int64(256)",
            "uint64(18446744073709551615)",
            "int16(-300)",
            "n",
            "0",
            "255",
        ] {
            for op in ["in", "not in"] {
                assert_ok(&prog(
                    &format!("{decl}\nint64 n = 256"),
                    &format!("print({p} {op} c)"),
                ));
            }
        }
    }
}

// --- #2700: bytes-like subsequence and bool probes -----------------------------

/// Every bytes-like probe value.
const BYTE_LIKE_PROBES: [&str; 5] = ["b\"a\"", "b\"\"", "bytearray(b\"b\")", "pb", "pv"];

#[test]
fn every_bytes_like_container_takes_every_bytes_like_probe() {
    for decl in BYTE_LIKES {
        for p in BYTE_LIKE_PROBES {
            for op in ["in", "not in"] {
                assert_ok(&prog(
                    &format!(
                        "{decl}\nbytearray pb = bytearray(b\"a\")\n\
                         bytes pr = b\"ab\"\nbytesview pv = pr.view(0, 1)"
                    ),
                    &format!("bool r = {p} {op} c\nprint(r)"),
                ));
            }
        }
    }
}

#[test]
fn every_bytes_like_container_takes_a_bool_byte_probe() {
    for decl in BYTE_LIKES {
        for p in ["True", "False", "flag", "not flag"] {
            assert_ok(&prog(
                &format!("{decl}\nbool flag = True"),
                &format!("print({p} in c, {p} not in c)"),
            ));
        }
    }
}

#[test]
fn a_non_byte_probe_is_still_zap4021() {
    for (decl, kind) in [
        ("bytes c = b\"ab\"", "bytes"),
        ("bytearray c = bytearray(b\"ab\")", "bytearray"),
        ("bytes raw = b\"ab\"\nbytesview c = raw.view()", "bytesview"),
    ] {
        for (probe, found) in [
            ("\"a\"", "str"),
            ("1.0", "float"),
            ("[97]", "list["),
            ("\"ab\"[0]", "char"),
            ("99999999999999999999", "bigint"),
        ] {
            let expr = format!("{probe} in c");
            let src = prog(decl, &format!("print({expr})"));
            assert_one(&src, "ZAP4021", &expr, &[&format!("'in <{kind}>'"), found]);
        }
    }
}

// --- #2672: fixed-tuple slice bounds --------------------------------------------

const T4: &str = "tuple[int64, str, float64, bool] t = (1, \"a\", 2.0, True)\nint64 k = 1";

#[test]
fn tuple_slice_bounds_fold_to_constants() {
    for (form, ty) in [
        ("[True:]", "tuple[str, float64, bool]"),
        ("[False:]", "tuple[int64, str, float64, bool]"),
        ("[:True]", "tuple[int64]"),
        ("[::True]", "tuple[int64, str, float64, bool]"),
        ("[1 + 1:]", "tuple[float64, bool]"),
        ("[3 - 2:4 - 1]", "tuple[str, float64]"),
        ("[2 * 1:]", "tuple[float64, bool]"),
        ("[7 // 2:]", "tuple[bool]"),
        ("[-7 // 2:]", "tuple[int64, str, float64, bool]"),
        ("[7 % 3:]", "tuple[str, float64, bool]"),
        ("[-7 % 3:]", "tuple[float64, bool]"),
        ("[2 ** 1:]", "tuple[float64, bool]"),
        ("[len(t) - 1:]", "tuple[bool]"),
        ("[-len(t):]", "tuple[int64, str, float64, bool]"),
        ("[:len(t) - 2]", "tuple[int64, str]"),
        ("[:-(1)]", "tuple[int64, str, float64]"),
        ("[::-(1 + 1)]", "tuple[bool, str]"),
        ("[len(t) // 2:len(t)]", "tuple[float64, bool]"),
        ("[(1 + 1) * 2 - 3:]", "tuple[str, float64, bool]"),
        ("[0x1:0b11]", "tuple[str, float64]"),
        ("[1_0 - 9:]", "tuple[str, float64, bool]"),
    ] {
        // `tuple[T]` alone is the variadic tuple, so only a result of two or
        // more fields is annotated; `auto` takes every result.
        if ty.contains(", ") {
            assert_ok(&prog(T4, &format!("{ty} r = t{form}\nprint(len(r))")));
        }
        assert_ok(&prog(T4, &format!("auto r = t{form}\nprint(len(r))")));
    }
    // The kept field types are exact (a wrong field type is ZAP4001).
    assert_ok(&prog(
        T4,
        "auto r = t[len(t) - 3:len(t) - 1]\nstr a = r[0]\nfloat64 b = r[1]",
    ));
    let src = prog(T4, "auto r = t[True:]\nint64 a = r[0]");
    assert_one_code(&src, "ZAP4001", &[]);
    // `bool` arithmetic is not Zap (`True + True` is ZAP4012), folded or not.
    let src = prog(T4, "print(t[::True + True])");
    assert_one_code(&src, "ZAP4012", &["bool"]);
}

#[test]
fn tuple_slice_len_reads_the_named_tuple() {
    // `len(u)` of another fixed tuple folds to that tuple's arity.
    assert_ok(&prog(
        &format!("{T4}\nauto u = (1, 2)"),
        "tuple[float64, bool] r = t[len(u):]",
    ));
    // An empty tuple's length is 0.
    assert_ok(&prog(
        &format!("{T4}\nauto e = ()"),
        "tuple[int64, str, float64, bool] r = t[len(e):]",
    ));
    // A parameter of a fixed-tuple type folds too.
    assert_ok(
        "def f((int64, str) p) -> (str,):\n    return p[len(p) - 1:]\n\n\
         def main():\n    print(f((1, \"a\")))\n",
    );
}

#[test]
fn tuple_slice_non_constant_bounds_are_zap4051_at_the_bound() {
    for (form, at) in [
        ("[k:]", "k"),
        ("[:k]", "k"),
        ("[::k]", "k"),
        ("[k + 1:]", "k + 1"),
        ("[1 + k:]", "1 + k"),
        ("[-k:]", "-k"),
        ("[len(xs):]", "len(xs)"),
        ("[len(vt):]", "len(vt)"),
        ("[len(\"ab\"):]", "len(\"ab\")"),
        ("[1 // 0:]", "1 // 0"),
        ("[1 % 0:]", "1 % 0"),
        ("[9223372036854775807 + 1:]", "9223372036854775807 + 1"),
        ("[f():]", "f()"),
        ("[1 << 1:]", "1 << 1"),
    ] {
        let src = format!(
            "def f() -> int64:\n    return 1\n\n{}",
            prog(
                &format!("{T4}\nlist[int64] xs = [1]\ntuple[int64] vt = tuple[int64]([1])"),
                &format!("print(t{form})"),
            )
        );
        assert_one(&src, "ZAP4051", at, &["compile-time-constant"]);
    }
}

#[test]
fn tuple_slice_float_valued_bound_is_the_bound_rule_first() {
    // `2 ** -1` is a float64: the bound rule rejects it before folding.
    let src = prog(T4, "print(t[2 ** -1:])");
    assert_one(
        &src,
        "ZAP4024",
        "2 ** -1",
        &["slice indices must be integers"],
    );
}

#[test]
fn tuple_slice_folded_zero_step_is_zap4024() {
    for (form, at) in [
        ("[::1 - 1]", "1 - 1"),
        ("[::False]", "False"),
        ("[::len(t) - 4]", "len(t) - 4"),
    ] {
        let src = prog(T4, &format!("print(t{form})"));
        assert_one(&src, "ZAP4024", at, &["slice step cannot be zero"]);
    }
}

#[test]
fn str_slice_bool_bound_is_unchanged() {
    assert_ok(&prog("str s = \"abc\"", "str r = s[True:]\nprint(r)"));
}

// --- #2699: fixed-tuple index ---------------------------------------------------

#[test]
fn tuple_index_folds_to_constants_and_counts_negative_from_the_end() {
    for (index, ty) in [
        ("0", "int64"),
        ("3", "bool"),
        ("-1", "bool"),
        ("-2", "float64"),
        ("-3", "str"),
        ("-4", "int64"),
        ("+1", "str"),
        ("True", "str"),
        ("False", "int64"),
        ("1 + 1", "float64"),
        ("3 - 1", "float64"),
        ("len(t) - 1", "bool"),
        ("-len(t)", "int64"),
        ("len(t) // 2", "float64"),
        ("7 % 4", "bool"),
        ("2 ** 1", "float64"),
        ("-(1)", "bool"),
        ("0x2", "float64"),
    ] {
        assert_ok(&prog(T4, &format!("{ty} r = t[{index}]\nprint(r)")));
    }
}

#[test]
fn tuple_index_out_of_range_after_folding_is_zap4050() {
    for (index, shown) in [
        ("4", "4"),
        ("-5", "-5"),
        ("len(t)", "4"),
        ("-len(t) - 1", "-5"),
        ("9223372036854775807", "9223372036854775807"),
        ("-9223372036854775807 - 1", "-9223372036854775808"),
    ] {
        let expr = format!("t[{index}]");
        let src = prog(T4, &format!("print({expr})"));
        assert_one(
            &src,
            "ZAP4050",
            &expr,
            &[&format!("tuple index {shown} out of range"), "4-element"],
        );
    }
    // The empty tuple has no index at all.
    let src = prog("auto e = ()", "print(e[-1])");
    assert_one(&src, "ZAP4050", "e[-1]", &["-1 out of range", "0-element"]);
}

#[test]
fn tuple_index_non_constant_is_zap4051() {
    for index in [
        "k",
        "k - 1",
        "-k",
        "len(xs)",
        "1 // 0",
        "9223372036854775807 + 1",
    ] {
        let expr = format!("t[{index}]");
        let src = prog(
            &format!("{T4}\nlist[int64] xs = [1]"),
            &format!("print({expr})"),
        );
        assert_one(&src, "ZAP4051", &expr, &["compile-time-constant"]);
    }
}

#[test]
fn a_shadowed_len_is_not_folded() {
    // A program-level `len` is a different function (#2458): never folded.
    let src = "def len(int64 x) -> int64:\n    return 0\n\n\
               def main():\n    auto t = (1, \"a\")\n    print(t[len(5)])\n";
    assert_one(src, "ZAP4051", "t[len(5)]", &["compile-time-constant"]);
}
