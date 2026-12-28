//! Borrowed views (`strview` / `bytesview`) on the capability table, as sema
//! reads it (epic #2645, decisions/lang/2668-view-index-slice-iter.md):
//!
//! - #2668 `v[i]`: a `strview` yields a `char` (code-point index, like `str`);
//!   a `bytesview` yields an `int64` byte (like `bytes`).
//! - #2670 `v[a:b:k]`: a stepped slice is an owned copy (`str` / `bytes`); a
//!   unit slice is still a sub-view. Sema decides it from the slice's form.
//! - #2676 iteration: `for c in v` yields what iterating the owning type
//!   yields.
//! - #2677 `int in bytesview`: a byte-value probe, like `int in bytes`.
//! - #2678 `str(v)` / `bytes(v)`: the explicit conversions accept a view.
//!
//! Store and delete stay rejected (a view is read-only). The grid is pinned in
//! `crates/sema_types/src/cap/tests.rs`, the lowered code in
//! `crates/ir/tests/cap_table_views_2668.rs`, and runtime values by the
//! `cap_views_2668` golden.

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

/// Exactly one diagnostic with `code` whose message has every needle
/// (location not pinned: an assignability error sits on the statement).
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

const SV: &str = "str s = \"héllo\"\nstrview v = s.view()";
const BV: &str = "bytes b = b\"hello\"\nbytesview v = b.view()";
/// A view of a view, and a view over an empty backing.
const SV_SUB: &str = "str s = \"héllo wörld\"\nstrview v = s.view(1, 8).view(2)";
const BV_SUB: &str = "bytes b = b\"hello world\"\nbytesview v = b.view(1, 8).view(2)";
const SV_EMPTY: &str = "str s = \"\"\nstrview v = s.view()";
const BV_EMPTY: &str = "bytes b = b\"\"\nbytesview v = b.view()";

/// Every strview declaration paired with every bytesview declaration.
const STRVIEWS: [&str; 3] = [SV, SV_SUB, SV_EMPTY];
const BYTESVIEWS: [&str; 3] = [BV, BV_SUB, BV_EMPTY];

// --- #2668: v[i] ---------------------------------------------------------------

/// Every integer index form: literals of both signs, bool, every fixed width,
/// a runtime value, an expression, a tier-1 enum is covered by the grid.
const INDEXES: [&str; 12] = [
    "0",
    "1",
    "-1",
    "-5",
    "100",
    "True",
    "n",
    "n - 1",
    "int8(1)",
    "int32(-2)",
    "uint8(2)",
    "usize(0)",
];

#[test]
fn index_a_strview_is_a_char() {
    for decl in STRVIEWS {
        for i in INDEXES {
            assert_ok(&prog(
                &format!("{decl}\nint64 n = 2"),
                &format!("char c = v[{i}]"),
            ));
        }
    }
}

#[test]
fn index_a_bytesview_is_an_int64() {
    for decl in BYTESVIEWS {
        for i in INDEXES {
            assert_ok(&prog(
                &format!("{decl}\nint64 n = 2"),
                &format!("int64 x = v[{i}]"),
            ));
        }
    }
}

#[test]
fn index_a_view_of_an_expression() {
    // The container need not be a name: a call result, a sub-view, a slice.
    for (decl, stmt) in [
        (SV, "char c = s.view(1)[0]"),
        (SV, "char c = v.view(1, 3)[-1]"),
        (SV, "char c = v[1:][0]"),
        (BV, "int64 x = b.view(1)[0]"),
        (BV, "int64 x = v.view(1, 3)[-1]"),
        (BV, "int64 x = v[1:][0]"),
    ] {
        assert_ok(&prog(decl, stmt));
    }
}

#[test]
fn index_result_types_do_not_cross() {
    // A strview element is a `char`, not an int; a bytesview element is an
    // `int64`, not a char or a str.
    assert_one_code(&prog(SV, "int64 x = v[0]"), "ZAP4001", &["char"]);
    assert_one_code(&prog(SV, "str t = v[0]"), "ZAP4001", &["char"]);
    assert_one_code(&prog(BV, "char c = v[0]"), "ZAP4001", &["int64"]);
    assert_one_code(&prog(BV, "str t = v[0]"), "ZAP4001", &["int64"]);
}

#[test]
fn index_a_view_element_in_expressions() {
    assert_ok(&prog(SV, "print(v[0] == 'h')\nprint(str(v[1]) + \"!\")"));
    assert_ok(&prog(
        BV,
        "print(v[0] + 1)\nprint(v[0] == 104)\nint64 t = v[0] * 2",
    ));
}

#[test]
fn index_a_view_with_a_non_integer_is_located_at_the_index() {
    for decl in [SV, BV] {
        for (stmt, at, ty) in [
            ("print(v[\"a\"])", "\"a\"", "str"),
            ("print(v[1.5])", "1.5", "float"),
            ("print(v[[1]])", "[1]", "list"),
            ("print(v[v])", "v]", "view"),
        ] {
            let src = prog(decl, stmt);
            let errs = sema_errors(&src);
            assert_eq!(errs.len(), 1, "{errs:?}\n{src}");
            assert_eq!(errs[0].0, "ZAP4024", "{errs:?}");
            let want = src.rfind(at).unwrap();
            assert_eq!(
                errs[0].2 as usize, want,
                "located at the index: {errs:?}\n{src}"
            );
            assert!(errs[0].1.contains(ty), "{errs:?}");
        }
    }
}

#[test]
fn store_and_del_on_a_view_stay_rejected() {
    // A view is read-only: indexing it reads, it never writes.
    for (decl, ty, val) in [(SV, "strview", "'x'"), (BV, "bytesview", "1")] {
        assert_one(
            &prog(decl, &format!("v[0] = {val}")),
            "ZAP4024",
            "v",
            &[ty, "immutable"],
        );
        assert_one(&prog(decl, "v[0] += 1"), "ZAP4024", "v", &[ty]);
        assert_one(&prog(decl, "del v[0]"), "ZAP4024", "v", &[ty, "deletion"]);
        assert_one(
            &prog(decl, &format!("v[0:1] = {val}")),
            "ZAP4024",
            "v",
            &[ty, "slice assignment"],
        );
    }
}

#[test]
fn the_old_index_reject_message_is_gone() {
    // #2678: the reject message used to suggest `str(v)` / `bytes(v)`.
    for decl in [SV, BV] {
        let errs = sema_errors(&prog(decl, "print(v[0])"));
        assert!(errs.is_empty(), "{errs:?}");
    }
}

// --- #2670: stepped slices -----------------------------------------------------

/// Stepped forms: each is an owned copy.
const STEPPED: [&str; 10] = [
    "[::2]",
    "[::-1]",
    "[1::2]",
    "[:3:2]",
    "[-1::-2]",
    "[4:1:-1]",
    "[None:None:-1]",
    "[::k]",
    "[::0]",
    "[::-k]",
];

/// Unit forms: each is still a sub-view over the same backing.
const UNIT: [&str; 8] = [
    "[1:3]", "[1:]", "[:2]", "[:]", "[-2:]", "[1:3:1]", "[None:2]", "[::None]",
];

#[test]
fn stepped_slice_of_a_strview_is_an_owned_str() {
    for decl in STRVIEWS {
        for form in STEPPED {
            assert_ok(&prog(
                &format!("{decl}\nint64 k = 2"),
                &format!("str t = v{form}"),
            ));
        }
    }
}

#[test]
fn stepped_slice_of_a_bytesview_is_owned_bytes() {
    for decl in BYTESVIEWS {
        for form in STEPPED {
            assert_ok(&prog(
                &format!("{decl}\nint64 k = 2"),
                &format!("bytes t = v{form}"),
            ));
        }
    }
}

#[test]
fn unit_slice_of_a_view_is_still_a_view() {
    for decl in STRVIEWS {
        for form in UNIT {
            assert_ok(&prog(decl, &format!("strview w = v{form}")));
        }
    }
    for decl in BYTESVIEWS {
        for form in UNIT {
            assert_ok(&prog(decl, &format!("bytesview w = v{form}")));
        }
    }
}

#[test]
fn the_slice_form_decides_the_result_type() {
    // A stepped slice is not a view, and a unit slice is not an owned value:
    // the type is chosen from the slice's form, not its runtime step.
    assert_one_code(&prog(SV, "strview w = v[::2]"), "ZAP4001", &["str"]);
    assert_one_code(&prog(BV, "bytesview w = v[::-1]"), "ZAP4001", &["bytes"]);
    let k = "int64 k = 1";
    assert_one_code(
        &prog(&format!("{SV}\n{k}"), "strview w = v[::k]"),
        "ZAP4001",
        &["str"],
    );
    assert_one_code(
        &prog(&format!("{BV}\n{k}"), "bytesview w = v[::k]"),
        "ZAP4001",
        &["bytes"],
    );
    // `auto` picks the owned type up for the stepped form, so owned methods
    // work on it with no `.to_str()`.
    assert_ok(&prog(SV, "auto t = v[::2]\nprint(t.upper())"));
    assert_ok(&prog(BV, "auto t = v[::2]\nprint(t.hex(), len(t))"));
}

#[test]
fn stepped_slice_results_chain() {
    // A copy is an ordinary `str` / `bytes`: it indexes, slices, iterates.
    assert_ok(&prog(
        SV,
        "char c = v[::2][0]\nstr t = v[::-1][1:]\nstrview w = v[::2].view()",
    ));
    assert_ok(&prog(
        BV,
        "int64 x = v[::2][0]\nbytes t = v[::-1][1:]\nbytesview w = v[::2].view()",
    ));
}

#[test]
fn a_non_integer_step_or_bound_is_still_located_at_the_bound() {
    for decl in [SV, BV] {
        for (form, at) in [
            ("[::1.5]", "1.5"),
            ("[\"a\"::2]", "\"a\""),
            ("[:1.0:-1]", "1.0"),
        ] {
            let src = prog(decl, &format!("print(len(v{form}))"));
            let errs = sema_errors(&src);
            assert_eq!(errs.len(), 1, "{errs:?}\n{src}");
            assert_eq!(errs[0].0, "ZAP4024", "{errs:?}");
            assert_eq!(
                errs[0].2 as usize,
                src.rfind(at).unwrap(),
                "{errs:?}\n{src}"
            );
            assert!(
                errs[0].1.contains("slice indices must be integers"),
                "{errs:?}"
            );
        }
    }
}

#[test]
fn the_old_stepped_reject_message_is_gone() {
    for decl in [SV, BV] {
        let errs = sema_errors(&prog(decl, "print(len(v[::2]))"));
        assert!(errs.is_empty(), "{errs:?}");
    }
}

// --- #2676: iteration ----------------------------------------------------------

#[test]
fn iterate_a_strview_yields_chars() {
    for decl in STRVIEWS {
        for body in [
            "for c in v:\n    char d = c",
            "for i, c in enumerate(v):\n    char d = c\n    int64 j = i",
            "list[char] xs = list(v)",
            "list[char] xs = [c for c in v]",
            "list[char] xs = sorted(v)",
            "set[char] cs = set(v)",
            "list[str] ys = [str(c) for c in v if c != 'l']",
            "print(\"\".join([str(c) for c in v]))",
            "print(any(c == 'é' for c in v))",
            "for a, b2 in zip(v, v):\n    char d = a",
        ] {
            assert_ok(&prog(decl, body));
        }
    }
}

#[test]
fn iterate_a_bytesview_yields_int64_bytes() {
    for decl in BYTESVIEWS {
        for body in [
            "for x in v:\n    int64 y = x",
            "for i, x in enumerate(v):\n    int64 y = x + i",
            "list[int64] xs = list(v)",
            "list[int64] xs = [x * 2 for x in v]",
            "list[int64] xs = sorted(v)",
            "set[int64] cs = set(v)",
            "int64 t = sum(v)",
            "print(max(v), min(b\"z\".view()))",
            "bytes c = bytes(list(v))",
        ] {
            assert_ok(&prog(decl, body));
        }
    }
}

#[test]
fn iteration_element_types_do_not_cross() {
    assert_one_code(
        &prog(SV, "for c in v:\n    int64 d = c"),
        "ZAP4001",
        &["char"],
    );
    assert_one_code(
        &prog(BV, "for x in v:\n    char d = x"),
        "ZAP4001",
        &["int64"],
    );
    assert_one_code(&prog(SV, "list[int64] xs = list(v)"), "ZAP4001", &["char"]);
    assert_one_code(&prog(BV, "list[char] xs = list(v)"), "ZAP4001", &["int64"]);
}

#[test]
fn the_old_iteration_reject_message_is_gone() {
    for decl in [SV, BV] {
        let errs = sema_errors(&prog(decl, "for c in v:\n    print(c)"));
        assert!(errs.is_empty(), "{errs:?}");
    }
}

// --- #2677: int in bytesview -----------------------------------------------------

#[test]
fn int_in_a_bytesview_is_a_byte_value_probe() {
    for decl in BYTESVIEWS {
        for probe in [
            "108",
            "0",
            "255",
            "256",
            "-1",
            "n",
            "uint8(104)",
            "int8(104)",
            "int32(104)",
            "uint64(104)",
        ] {
            assert_ok(&prog(
                &format!("{decl}\nint64 n = 104"),
                &format!("bool t = {probe} in v"),
            ));
            assert_ok(&prog(
                &format!("{decl}\nint64 n = 104"),
                &format!("bool t = {probe} not in v"),
            ));
        }
    }
}

#[test]
fn a_bool_probe_into_a_bytesview_is_rejected_like_bytes() {
    // `True in b` is not a byte probe for `bytes` either.
    for decl in [BV, "bytes v = b\"hello\""] {
        let errs = sema_errors(&prog(decl, "print(True in v)"));
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert_eq!(errs[0].0, "ZAP4021", "{errs:?}");
    }
}

#[test]
fn subsequence_in_a_bytesview_still_works() {
    for probe in ["b\"ll\"", "b\"\"", "v", "b.view(1, 3)", "v[1:2]"] {
        assert_ok(&prog(BV, &format!("bool t = {probe} in v")));
    }
}

#[test]
fn a_bad_probe_into_a_bytesview_names_both_forms() {
    for (probe, ty) in [
        ("\"l\"", "str"),
        ("s[0]", "char"),
        ("1.5", "float"),
        ("bigint(1)", "bigint"),
        ("s.view()", "strview"),
    ] {
        let src = prog(
            &format!("{BV}\nstr s = \"x\""),
            &format!("print({probe} in v)"),
        );
        assert_one_code(&src, "ZAP4021", &["'in <bytesview>'", "int", "bytes", ty]);
    }
}

#[test]
fn int_in_a_strview_stays_rejected() {
    // A `strview` holds text: an int probe is a type error, as on `str`.
    assert_one_code(
        &prog(SV, "print(1 in v)"),
        "ZAP4021",
        &["'in <strview>'", "found int"],
    );
}

// --- #2678: str(v) / bytes(v) ------------------------------------------------------

#[test]
fn str_of_a_view_is_a_str() {
    for decl in STRVIEWS.iter().chain(BYTESVIEWS.iter()) {
        assert_ok(&prog(decl, "str t = str(v)"));
    }
    assert_ok(&prog(SV, "print(str(v[1:3]).upper(), str(v.view(1)))"));
}

#[test]
fn bytes_of_a_view_is_bytes() {
    for decl in STRVIEWS.iter().chain(BYTESVIEWS.iter()) {
        assert_ok(&prog(decl, "bytes t = bytes(v)"));
    }
    assert_ok(&prog(
        BV,
        "print(bytes(v[1:3]).hex(), len(bytes(v.view(1))))",
    ));
}

#[test]
fn view_conversions_keep_their_other_rules() {
    // The encoding form of `bytes(...)` still needs a `str` source, and
    // `str(v, encoding)` still decodes `bytes` only.
    let errs = sema_errors(&prog(BV, "print(bytes(v, \"utf-8\"))"));
    assert_eq!(errs.len(), 1, "{errs:?}");
    let errs = sema_errors(&prog(SV, "print(len(bytes(v)))\nprint(bytearray(v))"));
    assert_eq!(
        errs.len(),
        1,
        "bytearray(view) is not part of #2678: {errs:?}"
    );
}
