//! #2490: `sorted()` / `list.sort()` / `min()` / `max()` of an element type
//! with no ordering is a located ZAP4024 at the call (it used to pass sema and
//! fail in lowering with an unlocated ZAP6001). #2491: `key=` accepts a
//! `lambda` (typed with the element as its parameter), a single-argument
//! builtin (`len`, `abs`, `str`, `int`, `float`, `ord`), `str.method`, a `def`
//! or any one-argument function value, and `key=None`; the key's result must
//! itself be orderable. Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String, usize)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message, e.span.start as usize))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

/// Exactly one error with `code` containing `needle`, located at `at`.
#[track_caller]
fn assert_one(src: &str, code: &str, needle: &str, at: &str) {
    let errs = sema_errors(src);
    let hits: Vec<_> = errs
        .iter()
        .filter(|(c, m, _)| c == code && m.contains(needle))
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "expected one {code} {needle:?}, got: {errs:?}"
    );
    assert_eq!(
        hits[0].2,
        src.find(at).expect("anchor"),
        "location: {errs:?}"
    );
}

const PRELUDE: &str = "struct P:
    int64 x

@derive(Ord)
value struct Q:
    int64 x

enum Color:
    Red
    Green

enum Sh:
    Circle(float64 r)
    Pt

def neg(int64 v) -> int64:
    return -v

def two(int64 a, int64 b) -> int64:
    return a + b

def as_p(int64 v) -> P:
    return P(v)

";

fn prog(body: &str) -> String {
    format!("{PRELUDE}def main():\n{body}\n")
}

// --- #2490: non-orderable elements are located sema errors ----------------

#[test]
fn issue_repro_sort_and_sorted() {
    let src = prog("    list[P] ps = [P(1)]\n    ps.sort()\n    print(len(sorted(ps)))");
    assert_one(
        &src,
        "ZAP4024",
        "list.sort() over elements of type P",
        "ps.sort()",
    );
    assert_one(
        &src,
        "ZAP4024",
        "sorted() over elements of type P",
        "sorted(ps)",
    );
}

#[test]
fn every_non_orderable_element_kind() {
    for (decl, ty) in [
        ("list[P] xs = [P(1)]", "P"),
        ("list[list[int64]] xs = [[1]]", "list[int64]"),
        ("list[Optional[int64]] xs = [None, 1]", "Optional[int64]"),
        ("list[Sh] xs = [Sh.Pt]", "Sh"),
        (
            "list[dict[str, int64]] xs = [{\"a\": 1}]",
            "dict[str, int64]",
        ),
        ("list[set[int64]] xs = [{1}]", "set[int64]"),
        ("list[(int64, P)] xs = [(1, P(1))]", "(int64, P)"),
    ] {
        for call in ["sorted(xs)", "min(xs)", "max(xs)"] {
            let src = prog(&format!("    {decl}\n    print({call})"));
            let name = &call[..call.find('(').unwrap()];
            assert_one(
                &src,
                "ZAP4024",
                &format!("{name}() over elements of type {ty}"),
                call,
            );
        }
        let src = prog(&format!("    {decl}\n    xs.sort()"));
        assert_one(&src, "ZAP4024", "list.sort()", "xs.sort()");
    }
}

#[test]
fn every_orderable_element_kind() {
    for decl in [
        "list[int64] xs = [2, 1]",
        "list[int8] xs = [2, 1]",
        "list[float64] xs = [2.0, 1.0]",
        "list[str] xs = [\"b\", \"a\"]",
        "list[bytes] xs = [b\"b\", b\"a\"]",
        "list[char] xs = [char(98), char(97)]",
        "list[bool] xs = [True, False]",
        "list[Color] xs = [Color.Green, Color.Red]",
        "list[Q] xs = [Q(2), Q(1)]",
        "list[(int64, str)] xs = [(2, \"a\"), (1, \"b\")]",
        "list[(str, (int64, float64))] xs = [(\"a\", (1, 2.0))]",
    ] {
        assert_ok(&prog(&format!(
            "    {decl}\n    xs.sort()\n    xs.sort(reverse=True)\n    \
             print(sorted(xs), min(xs), max(xs))"
        )));
    }
}

#[test]
fn key_none_means_no_key() {
    assert_ok(&prog(
        "    list[int64] xs = [2, 1]\n    xs.sort(key=None)\n    \
         print(sorted(xs, key=None), min(xs, key=None), max(xs, key=None))",
    ));
    let src = prog("    list[P] ps = [P(1)]\n    print(sorted(ps, key=None))");
    assert_one(
        &src,
        "ZAP4024",
        "sorted() over elements of type P",
        "sorted(",
    );
}

#[test]
fn a_key_makes_any_element_sortable() {
    assert_ok(&prog(
        "    list[P] ps = [P(2), P(1)]\n    ps.sort(key=lambda p: p.x)\n    \
         print(len(sorted(ps, key=lambda p: p.x)), min(ps, key=lambda p: p.x).x, \
         max(ps, key=lambda p: p.x).x)",
    ));
}

#[test]
fn list_sort_rejects_positional_and_unknown_keywords() {
    let src = prog("    list[int64] xs = [1]\n    xs.sort(5)");
    assert_one(&src, "ZAP4025", "only the keyword arguments", "5)");
    let src = prog("    list[int64] xs = [1]\n    xs.sort(cmp=neg)");
    assert_one(&src, "ZAP4023", "unexpected keyword argument 'cmp'", "neg)");
}

// --- #2491: key= forms ----------------------------------------------------

#[test]
fn issue_repro_lambda_and_len_keys() {
    assert_ok(&prog(
        "    list[int64] l = [3, 1, 2]\n    print(sorted(l, key=lambda v: -v))\n    \
         dict[str, int64] d = {\"bb\": 1, \"a\": 2}\n    print(sorted(d, key=len))",
    ));
}

#[test]
fn every_key_form_on_every_ordering_builtin() {
    for (decl, key) in [
        ("list[int64] xs = [3, 1]", "lambda v: -v"),
        ("list[int64] xs = [3, 1]", "lambda v: v % 2"),
        ("list[int64] xs = [3, -1]", "abs"),
        ("list[int64] xs = [3, 1]", "str"),
        ("list[int64] xs = [3, 1]", "neg"),
        ("list[int64] xs = [3, 1]", "lambda v: (v % 2, -v)"),
        ("list[int64] xs = [3, 1]", "lambda v: float(v) / 2.0"),
        ("list[str] xs = [\"bb\", \"a\"]", "len"),
        ("list[str] xs = [\"B\", \"a\"]", "str.lower"),
        ("list[str] xs = [\"2\", \"10\"]", "int"),
        ("list[str] xs = [\"2\", \"10\"]", "float"),
        ("list[char] xs = [char(98), char(97)]", "ord"),
        ("list[P] xs = [P(2)]", "lambda p: p.x"),
        ("set[str] xs = {\"bb\", \"a\"}", "len"),
        ("dict[str, int64] xs = {\"bb\": 1}", "len"),
    ] {
        let sortable = decl.starts_with("list");
        let mut body = format!(
            "    {decl}\n    print(sorted(xs, key={key}), min(xs, key={key}), max(xs, key={key}))"
        );
        if sortable {
            body.push_str(&format!("\n    xs.sort(key={key}, reverse=True)"));
        }
        assert_ok(&prog(&body));
    }
}

#[test]
fn a_lambda_body_is_typed_against_the_element() {
    // `v` is a str, so `v + 1` is a located type error inside the lambda.
    let errs = sema_errors(&prog(
        "    list[str] xs = [\"a\"]\n    print(sorted(xs, key=lambda v: v + 1))",
    ));
    assert!(
        errs.iter().any(|(c, _, _)| c.starts_with("ZAP40")),
        "expected a type error from the lambda body, got {errs:?}"
    );
}

#[test]
fn a_local_named_like_a_builtin_is_not_the_builtin() {
    // `len` here is a local function value, not the builtin.
    assert_ok(&prog(
        "    fn(int64) -> int64 len = neg\n    list[int64] xs = [1, 2]\n    \
         print(sorted(xs, key=len))",
    ));
}

#[test]
fn key_shape_errors_are_located() {
    let src = prog("    list[int64] xs = [1]\n    print(sorted(xs, key=lambda a, b: a))");
    assert_one(
        &src,
        "ZAP4024",
        "must take 1 argument(s), this lambda takes 2",
        "lambda a",
    );
    let src = prog("    list[int64] xs = [1]\n    print(sorted(xs, key=5))");
    assert_one(&src, "ZAP4024", "must be a function", "5))");
    let src = prog("    list[int64] xs = [1]\n    print(min(xs, key=two))");
    assert_one(
        &src,
        "ZAP4024",
        "must be a function of 1 argument(s)",
        "two))",
    );
    let src = prog("    list[str] xs = [\"a\"]\n    print(max(xs, key=neg))");
    assert_one(&src, "ZAP4024", "must accept the element type str", "neg))");
}

#[test]
fn a_key_result_must_be_orderable() {
    let src = prog("    list[int64] xs = [1]\n    print(sorted(xs, key=as_p))");
    assert_one(
        &src,
        "ZAP4024",
        "key= returns P, which is not orderable",
        "as_p))",
    );
    let src = prog("    list[int64] xs = [1]\n    xs.sort(key=lambda v: [v])");
    assert_one(&src, "ZAP4024", "key= returns list[int64]", "lambda v");
}
