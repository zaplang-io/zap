//! Stores through an advanced subscript, as sema reads them (epic #2645):
//! an index array combined with other axes (`m[ix, 0:1] = v`, #2686), a lone
//! index array or mask and their `OP=` / chained forms (#2689, #2690), a mask
//! with other axes (#2691), and a slice-expression index (#2696).
//!
//! These pin the FRONT END: every advanced store is admitted (the ZAP4024
//! "combined with other axes" rejection is gone) and takes the values a region
//! store takes, a numeric scalar or an array, with anything else a located
//! ZAP4001 at the value. (A non-integer index part is not yet a sema error,
//! #2627; lowering locates it, `crates/ir/tests/cap_table_2686.rs`.) The
//! lowered code is pinned in
//! `crates/ir/tests/cap_table_2686.rs`, runtime values (NumPy semantics) by
//! the `cap_range_fancy_2662` golden.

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

const DECLS: &str = "auto a = array[i64]([1, 2, 3])\n\
                     auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n\
                     auto f = array[f64]([0.5, 1.5, 2.5])\n\
                     auto ix = array[i64]([0, 1])\n\
                     auto jx = array[i64]([1, 0])\n\
                     auto mk = array[bool]([True, False, True])\n\
                     auto v2 = array[i64]([7, 8])";

const TARGETS: &[&str] = &[
    "m[ix, 0:1]",
    "m[ix, 1:]",
    "m[0:2, ix]",
    "m[:, ix]",
    "m[ix, 0]",
    "m[1, ix]",
    "m[ix, jx]",
    "m[ix]",
    "a[ix]",
    "a[mk]",
    "m[0, mk]",
    "m[:, mk]",
    "a[ix[0:1]]",
    "m[ix[::-1], 0]",
];

#[test]
fn every_advanced_store_accepts_numeric_scalars_and_arrays() {
    for t in TARGETS {
        for v in [
            "5", "-1", "2.5", "True", "v2", "a", "f", "a[ix]", "v2[0]", "uint8(3)",
        ] {
            assert_ok(&prog(DECLS, &format!("{t} = {v}")));
        }
    }
}

#[test]
fn every_advanced_store_rejects_other_values_at_the_value() {
    for t in TARGETS {
        for (decl, v, ty) in [
            ("str s = \"x\"", "s", "str"),
            ("list[int64] xs = [1]", "xs", "list[int64]"),
            ("bytes bs = b\"x\"", "bs", "bytes"),
        ] {
            let src = prog(&format!("{DECLS}\n{decl}"), &format!("{t} = {v}"));
            assert_one(&src, "ZAP4001", v, &[ty, "numeric scalar or an array"]);
        }
    }
}

#[test]
fn augmented_and_chained_advanced_stores_are_accepted() {
    for t in TARGETS {
        for op in ["+=", "-=", "*=", "/="] {
            assert_ok(&prog(DECLS, &format!("{t} {op} 1")));
        }
        assert_ok(&prog(DECLS, &format!("{t} += v2[0]")));
    }
    assert_ok(&prog(DECLS, "a[ix] = m[ix, 0] = 3"));
    assert_ok(&prog(DECLS, "a[mk] = a[ix] = v2"));
}

#[test]
fn the_other_axes_rejection_is_gone() {
    for t in TARGETS {
        let errs = sema_errors(&prog(DECLS, &format!("{t} = 5")));
        assert!(
            errs.iter().all(|e| !e.1.contains("other axes")),
            "{t}: {errs:?}"
        );
    }
}
