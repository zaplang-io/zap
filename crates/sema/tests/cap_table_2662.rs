//! Range slicing (#2662) and rendering (#2692), as sema reads them (epic
//! #2645).
//!
//! These pin the FRONT END: a range slice is admitted by the slice-load row's
//! `RangeSub` cell and typed `range` (so every range row reads the result: a
//! second slice, `len`, index, `in`, iteration, a `range` parameter); its
//! bounds follow the integer bound rule of every slice; a range slice store or
//! `del` stays an immutable-sequence rejection; an Optional range is ZAP4102;
//! and `str` / `repr` / `ascii` / an f-string accept a range. The grid is
//! pinned in `crates/sema_types/src/cap/tests.rs`, the lowered code in
//! `crates/ir/tests/cap_table_2662.rs`, runtime values by the
//! `cap_range_fancy_2662` golden.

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
}

fn prog(decls: &str, body: &str) -> String {
    let mut s = String::from("def main():\n");
    for line in decls.lines().chain(body.lines()) {
        s.push_str("    ");
        s.push_str(line);
        s.push('\n');
    }
    s
}

const R: &str = "auto r = range(0, 20, 2)";

// --- r[lo:hi:step] (#2662) ----------------------------------------------------

#[test]
fn every_slice_form_of_a_range_is_admitted() {
    for form in [
        "[1:4]",
        "[:]",
        "[::]",
        "[2:]",
        "[:3]",
        "[::2]",
        "[::-1]",
        "[-3:-1]",
        "[5:1:-2]",
        "[100:]",
        "[-100:100:3]",
        "[None:None:None]",
        "[None:3]",
        "[::0]",
    ] {
        assert_ok(&prog(R, &format!("print(len(r{form}))")));
    }
}

#[test]
fn a_range_slice_is_typed_range() {
    // Annotating the result `range` and passing it to a `range` parameter
    // both type-check; every range row then reads it.
    assert_ok(&prog(
        R,
        "range s = r[1:4]\nrange t = s[::-1]\nprint(len(t), t[0], t[-1], 4 in t)\n\
         for x in t:\n    print(x)\nprint(list(t), sum(t))",
    ));
    assert_ok(
        "def first(range r) -> int64:\n    return r[0]\n\n\
         def main():\n    print(first(range(10)[3:]))\n",
    );
    // A slice of a range literal and a slice of a slice.
    assert_ok(&prog("", "print(len(range(10)[2:8:2][1:][::-1]))"));
}

#[test]
fn a_range_slice_is_not_a_list() {
    // The result is a `range`, not a `list[int64]` (#2662 keeps CPython's
    // lazy form).
    let src = prog(R, "list[int64] xs = r[1:3]");
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "ZAP4001", "{errs:?}");
    assert!(errs[0].1.contains("range"), "{errs:?}");
    // `list(...)` still materializes one.
    assert_ok(&prog(R, "list[int64] xs = list(r[1:3])"));
}

#[test]
fn range_slice_bounds_follow_the_integer_rule() {
    for (decl, bound, ty) in [
        ("float64 f = 0.5", "f", "float64"),
        ("str s = \"1\"", "s", "str"),
        ("auto ix = array[i64]([1])", "ix", "array"),
    ] {
        for form in ["[{b}:]", "[:{b}]", "[::{b}]"] {
            let src = prog(
                &format!("{R}\n{decl}"),
                &format!("print(len(r{}))", form.replace("{b}", bound)),
            );
            assert_one(
                &src,
                "ZAP4024",
                bound,
                &["slice indices must be integers or None", ty],
            );
        }
    }
    // Every integer width, a bool and a dynamic value are integer bounds.
    assert_ok(&prog(
        &format!("{R}\nint8 a = 1\nuint64 b = 3\nbool c = True\nint32 d = -1"),
        "print(len(r[a:b:c]), len(r[d::-1]), len(r[c:]))",
    ));
}

#[test]
fn range_slice_store_and_del_stay_immutable_rejections() {
    assert_one(
        &prog(&format!("{R}\nlist[int64] xs = [1]"), "r[1:2] = xs"),
        "ZAP4024",
        "r",
        &["range", "immutable", "slice assignment"],
    );
    assert_one(
        &prog(R, "del r[1:2]"),
        "ZAP4024",
        "r",
        &["range", "immutable", "slice deletion"],
    );
}

#[test]
fn an_optional_range_slice_is_zap4102() {
    let src = prog("Optional[range] o = range(3)", "print(len(o[1:]))");
    assert_one(&src, "ZAP4102", "o", &["possibly-None", "Optional[range]"]);
}

// --- rendering a range (#2692) -----------------------------------------------

#[test]
fn every_render_builtin_accepts_a_range() {
    for body in [
        "print(r)",
        "print(str(r))",
        "print(repr(r))",
        "print(ascii(r))",
        "print(f\"{r}\")",
        "print(f\"{r} and {r[1:]}\")",
        "str s = str(r[::-1])\nprint(s)",
        "list[range] ls = [r, range(3)]\nprint(ls)",
        "auto t = (r, 1)\nprint(t)",
    ] {
        assert_ok(&prog(R, body));
    }
}
