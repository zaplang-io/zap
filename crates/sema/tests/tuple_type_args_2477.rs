//! #2477: `tuple[A, B, ...]` with two or more type arguments is the fixed tuple
//! `(A, B, ...)` in sema (Python's meaning); before #2477 it was the variadic
//! `tuple[A]` with every later argument silently dropped. The one-argument
//! `tuple[T]` and `tuple[T, ...]` stay variadic. Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(src: &str, code: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m)| c == code && m.contains(needle)),
        "expected {code} containing {needle:?}, got: {errs:?}"
    );
}

#[test]
fn issue_repro_type_checks() {
    assert_ok(
        "def f(tuple[str, int64] t) -> int64:\n    return t[1]\n\n\
         def main():\n    print(f((\"a\", 2)))\n    tuple[str, int64] u = (\"a\", 2)\n    print(u[1] + 1)\n",
    );
}

#[test]
fn multi_argument_tuple_is_the_same_type_as_the_paren_form() {
    assert_ok(
        "def f((str, int64) t) -> tuple[str, int64]:\n    return t\n\n\
         def main():\n    tuple[str, int64] a = (\"x\", 1)\n    (str, int64) b = a\n    print(f(b)[0])\n",
    );
}

#[test]
fn element_types_are_checked_per_position() {
    assert_code(
        "def main():\n    tuple[str, int64] u = (1, \"a\")\n",
        "ZAP4001",
        "(str, int64)",
    );
    assert_code(
        "def main():\n    tuple[str, int64] u = (\"a\", 2)\n    str s = u[1]\n",
        "ZAP4001",
        "int64",
    );
}

#[test]
fn arity_is_checked() {
    assert_code(
        "def main():\n    tuple[str, int64] u = (\"a\", 2, 3)\n",
        "ZAP4001",
        "(str, int64)",
    );
}

#[test]
fn three_element_tuple_unpacks() {
    assert_ok(
        "def main():\n    tuple[str, int64, bool] t = (\"a\", 1, True)\n    auto (s, n, b) = t\n    print(s)\n    print(n + 1)\n    print(b)\n",
    );
}

#[test]
fn optional_tuple_parameter() {
    // The prelude's `http.Client(source_address=...)` shape (#2467 note).
    assert_ok(
        "def f(Optional[tuple[str, int64]] a = None) -> int64:\n    if a.is_some():\n        return a.unwrap()[1]\n    return 0\n\n\
         def main():\n    print(f((\"h\", 80)))\n    print(f())\n",
    );
}

#[test]
fn one_argument_and_ellipsis_forms_stay_variadic() {
    assert_ok(
        "def f(tuple[int64] t) -> int64:\n    return len(t)\n\n\
         def g(tuple[int64, ...] t) -> int64:\n    return len(t)\n\n\
         def main():\n    tuple[int64] a = tuple([1, 2, 3])\n    tuple[int64, ...] b = a\n    print(f(b) + g(a))\n",
    );
}

#[test]
fn variadic_and_fixed_do_not_mix() {
    assert_code(
        "def main():\n    tuple[int64, int64] a = (1, 2)\n    tuple[int64] b = a\n",
        "ZAP4001",
        "tuple[int64]",
    );
}
