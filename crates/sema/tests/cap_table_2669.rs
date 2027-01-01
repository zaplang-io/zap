//! The capability table's mutation rows for the byte and list sequences, as
//! sema reads them (epic #2645): `del b[i]` on a bytearray (#2669), slice
//! assignment into a bytearray or a numeric array (#2671), array region stores
//! through a slice axis (#2682) or a partial integer index (#2685), and
//! `del c[lo:hi:step]` (#2683).
//!
//! These pin the FRONT END: positive guards for every new `Lower` cell; one
//! test per `Reject` cell asserting its code, its location and its source type
//! name; the bytearray slice store's right-hand-side rule (bytes, bytearray or
//! `list[int]`, as CPython); and the rows this work left alone. The grid is
//! pinned in `crates/sema_types/src/cap/tests.rs`, the lowered code in
//! `crates/ir/tests/cap_table_2669.rs`, runtime values by the
//! `cap_mutation_2669` golden.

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

const BA: &str = "bytearray b = bytearray(b\"abcdef\")";

// --- del b[i] (#2669) --------------------------------------------------------

#[test]
fn bytearray_del_accepts_every_integer_index() {
    for idx in [
        "0",
        "-1",
        "100",
        "True",
        "uint8(1)",
        "int32(-2)",
        "uint64(0)",
        "len(b) - 1",
        "b[0]",
    ] {
        assert_ok(&prog(BA, &format!("del b[{idx}]")));
    }
    // A parameter, a field, and a bytearray slice's result.
    assert_ok(
        "struct Box:\n    bytearray b\n\ndef drop(bytearray b, int64 i):\n    del b[i]\n\ndef main():\n    Box x = Box(bytearray(b\"ab\"))\n    del x.b[0]\n    drop(x.b, 0)\n",
    );
}

#[test]
fn bytearray_del_non_integer_index_is_zap4024_at_the_index() {
    for (decl, ty) in [
        ("str bad = \"k\"", "str"),
        ("float64 bad = 0.5", "float64"),
        ("bytes bad = b\"x\"", "bytes"),
        ("bigint bad = bigint(1)", "bigint"),
        ("Optional[int64] bad = 1", "Optional[int64]"),
        ("list[int64] bad = [1]", "list[int64]"),
    ] {
        let src = prog(&format!("{BA}\n{decl}"), "del b[bad]");
        assert_one(&src, "ZAP4024", "bad", &["indices must be integers", ty]);
    }
}

#[test]
fn del_of_an_optional_bytearray_is_zap4102() {
    let src = prog("Optional[bytearray] o = bytearray(b\"a\")", "del o[0]");
    assert_one(
        &src,
        "ZAP4102",
        "o",
        &["possibly-None", "Optional[bytearray]"],
    );
}

#[test]
fn immutable_byte_sequences_still_reject_del() {
    for (decl, base, ty) in [
        ("bytes s = b\"ab\"", "s", "bytes"),
        (
            "bytes o = b\"ab\"\nbytesview s = o.view()",
            "s",
            "bytesview",
        ),
        ("auto s = array[f64]([1.0])", "s", "array[f64]"),
    ] {
        let src = prog(decl, &format!("del {base}[0]"));
        assert_one(
            &src,
            "ZAP4024",
            base,
            &[ty, "does not support item deletion"],
        );
    }
}

// --- b[lo:hi:step] = ys (#2671) ----------------------------------------------

#[test]
fn bytearray_slice_store_accepts_bytes_like_and_int_lists() {
    for rhs in [
        "b\"XY\"",
        "b\"\"",
        "bytes(b)",
        "bytearray(b\"XY\")",
        "b",
        "b[1:3]",
        "[1, 2, 3]",
        "[]",
        "list(b)",
        "[255, 0]",
        "[256]",
    ] {
        for form in [
            "[1:3]", "[:]", "[::2]", "[::-1]", "[None:2]", "[4:0:-2]", "[100:]",
        ] {
            assert_ok(&prog(BA, &format!("b{form} = {rhs}")));
        }
    }
    assert_ok(&prog(
        &format!("{BA}\nlist[int32] ns = [int32(1)]"),
        "b[0:1] = ns",
    ));
    assert_ok(&prog(
        &format!("{BA}\nint64 lo = 1\nint64 st = 2"),
        "b[lo::st] = b\"x\"",
    ));
}

#[test]
fn bytearray_slice_store_rejects_other_values_at_the_value() {
    // CPython: "can assign only bytes, buffers, or iterables of ints in
    // range(0, 256)" (TypeError).
    for (decl, ty) in [
        ("int64 v = 5", "int64"),
        ("str v = \"xy\"", "str"),
        ("float64 v = 1.0", "float64"),
        ("list[str] v = [\"a\"]", "list[str]"),
        ("list[float64] v = [1.0]", "list[float64]"),
        ("list[bool] v = [True]", "list[bool]"),
        ("Optional[bytes] v = b\"a\"", "Optional[bytes]"),
        ("set[int64] v = {1}", "set[int64]"),
        ("auto v = (1, 2)", "(int64, int64)"),
    ] {
        let src = prog(&format!("{BA}\n{decl}"), "b[0:1] = v");
        assert_one(
            &src,
            "ZAP4001",
            "v",
            &[ty, "slice of bytearray", "list[int]"],
        );
    }
}

#[test]
fn bytearray_slice_store_non_integer_bound_is_zap4024_at_the_bound() {
    let src = prog(&format!("{BA}\nfloat64 bad = 0.5"), "b[bad:] = b\"x\"");
    assert_one(
        &src,
        "ZAP4024",
        "bad",
        &["slice indices must be integers or None", "float64"],
    );
}

// --- del c[lo:hi:step] (#2683) -----------------------------------------------

#[test]
fn slice_del_is_accepted_on_lists_and_bytearrays() {
    for decl in [
        BA,
        "list[int64] b = [1, 2, 3]",
        "list[str] b = [\"a\"]",
        "list[list[int64]] b = [[1]]",
        "list[Optional[int64]] b = [None]",
    ] {
        for form in [
            "[1:3]",
            "[:]",
            "[::2]",
            "[::-1]",
            "[-2:]",
            "[None:None:None]",
            "[5:1]",
            "[100:]",
        ] {
            assert_ok(&prog(decl, &format!("del b{form}")));
        }
    }
    assert_ok(&prog(
        "list[int64] xs = [1]\nint64 lo = 0\nint64 st = -1",
        "del xs[lo::st]",
    ));
    // Generic code: decided on the concrete type after specialization.
    assert_ok(
        "def drop[T](list[T] xs):\n    del xs[0:1]\n\ndef main():\n    list[int64] xs = [1, 2]\n    drop(xs)\n",
    );
}

#[test]
fn slice_del_of_an_immutable_sequence_is_zap4024() {
    for (decl, base, ty) in [
        ("str s = \"abc\"", "s", "str"),
        ("bytes s = b\"abc\"", "s", "bytes"),
        ("tuple[int64] s = tuple[int64]([1])", "s", "tuple[int64]"),
        ("auto s = (1, 2)", "s", "(int64, int64)"),
        ("auto s = range(3)", "s", "range"),
        ("str o = \"ab\"\nstrview s = o.view()", "s", "strview"),
        (
            "bytes o = b\"ab\"\nbytesview s = o.view()",
            "s",
            "bytesview",
        ),
    ] {
        let src = prog(decl, &format!("del {base}[0:1]"));
        assert_one(&src, "ZAP4024", base, &[ty, "immutable", "slice deletion"]);
    }
}

#[test]
fn slice_del_of_an_unsliceable_value_is_zap4024() {
    for (decl, base, ty) in [
        ("deque[int64] s = deque[int64]([1])", "s", "deque[int64]"),
        ("dict[int64, int64] s = {1: 1}", "s", "dict[int64, int64]"),
        ("set[int64] s = {1}", "s", "set[int64]"),
        ("auto s = array[f64]([1.0])", "s", "array[f64]"),
        ("int64 s = 1", "s", "int64"),
    ] {
        let src = prog(decl, &format!("del {base}[0:1]"));
        assert_one(
            &src,
            "ZAP4024",
            base,
            &[ty, "does not support slice deletion"],
        );
    }
}

#[test]
fn slice_del_of_an_optional_or_a_struct() {
    let src = prog("Optional[list[int64]] o = [1]", "del o[0:1]");
    assert_one(&src, "ZAP4102", "o", &["possibly-None"]);
    let src = "struct Grid:\n    list[int64] xs\n\n    def __delitem__(self, int64 i):\n        self.xs.pop(i)\n\ndef main():\n    Grid g = Grid([1])\n    del g[0:1]\n";
    assert_one(src, "ZAP4071", "g", &["Grid", "does not support slicing"]);
}

#[test]
fn slice_del_non_integer_bound_is_zap4024_at_the_bound() {
    for (decl, ty) in [
        ("float64 bad = 0.5", "float64"),
        ("str bad = \"1\"", "str"),
        ("Optional[int64] bad = 1", "Optional[int64]"),
    ] {
        for form in ["[bad:]", "[:bad]", "[::bad]"] {
            let src = prog(
                &format!("list[int64] xs = [1]\n{decl}"),
                &format!("del xs{form}"),
            );
            assert_one(
                &src,
                "ZAP4024",
                "bad",
                &["slice indices must be integers or None", ty],
            );
        }
    }
}

#[test]
fn del_of_a_name_is_still_a_parse_error() {
    let (_t, perrs, _l) = check_str("def main():\n    int64 x = 1\n    del x\n");
    assert!(
        perrs.iter().any(|e| e.code.to_string() == "ZAP2013"),
        "{perrs:?}"
    );
}

// --- array region stores (#2671, #2682, #2685) --------------------------------

const M: &str = "auto m = array[i64]([[1, 2, 3], [4, 5, 6]])";

#[test]
fn array_region_stores_accept_scalars_and_arrays() {
    let a = "auto a = array[i64]([1, 2, 3, 4])";
    for form in ["[1:3]", "[::2]", "[::-1]", "[:]", "[None:2]", "[100:]"] {
        for rhs in [
            "0",
            "2.5",
            "True",
            "uint8(1)",
            "array[i64]([9])",
            "array[f64]([1.0, 2.0])",
            "a",
            "a[::-1]",
        ] {
            assert_ok(&prog(a, &format!("a{form} = {rhs}")));
        }
    }
    for stmt in [
        "m[:, 0] = array[i64]([7, 8])",
        "m[0] = 0",
        "m[1] = array[i64]([1, 2, 3])",
        "m[:, 1:] = array[i64]([9, 9])",
        "m[0:1, :] = array[i64]([[4, 5, 6]])",
        "m[1, ::2] = 0.5",
        "m[0:2] = array[i64]([10, 20, 30])",
        "m[0] += 1",
        "m[:, 2] *= 2",
        "m[0, 1:] -= array[i64]([1, 1])",
    ] {
        assert_ok(&prog(M, stmt));
    }
    assert_ok(&prog(
        &format!("{M}\nauto n = array[i64]([[0, 0, 0], [0, 0, 0]])"),
        "m[0] = n[1] = 3",
    ));
    assert_ok(&prog(
        &format!("{M}\nint64 lo = 1\nint64 st = 2"),
        "m[lo::st] = 0",
    ));
}

#[test]
fn array_region_rejects_a_non_numeric_value_at_the_value() {
    for (decl, ty) in [
        ("list[int64] v = [1, 2]", "list[int64]"),
        ("str v = \"x\"", "str"),
        ("bytes v = b\"x\"", "bytes"),
        ("Optional[int64] v = 1", "Optional[int64]"),
        ("auto v = (1, 2)", "(int64, int64)"),
    ] {
        for target in ["a[0:2]", "m[:, 0]", "m[0]", "m[0, 1:]"] {
            let src = prog(
                &format!("auto a = array[i64]([1, 2, 3])\n{M}\n{decl}"),
                &format!("{target} = v"),
            );
            assert_one(
                &src,
                "ZAP4001",
                "v",
                &[ty, "a region of array", "numeric scalar or an array"],
            );
        }
    }
}

#[test]
fn array_scalar_slot_store_keeps_its_rule() {
    // A full integer index is one element: an array value is not a scalar.
    let src = prog(&format!("{M}\nstr v = \"x\""), "m[0, 1] = v");
    assert_one(&src, "ZAP4001", "v", &["numeric scalar"]);
    assert_ok(&prog(M, "m[1, 2] = 7"));
}

#[test]
fn array_mixed_index_array_store_is_zap4024_at_the_index_array() {
    let src = prog(&format!("{M}\nauto ix = array[i64]([0])"), "m[ix, 0:1] = 5");
    assert_one(
        &src,
        "ZAP4024",
        "ix",
        &["index array combined with other axes"],
    );
    // A lone index array or mask still scatters (#510).
    assert_ok(&prog(
        &format!("{M}\nauto ix = array[i64]([0])"),
        "m[ix] = 5",
    ));
    assert_ok(&prog("auto a = array[i64]([1, 2])", "a[a > 1] = 0"));
}

#[test]
fn array_region_non_integer_slice_bound_is_zap4024() {
    let src = prog(
        "auto a = array[i64]([1, 2])\nfloat64 bad = 0.5",
        "a[bad:] = 0",
    );
    assert_one(
        &src,
        "ZAP4024",
        "bad",
        &["slice indices must be integers or None", "float64"],
    );
}
