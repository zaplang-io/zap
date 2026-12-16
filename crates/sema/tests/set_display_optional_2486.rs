//! #2486: a set display that mixes `None` with values is a `set[Optional[T]]`
//! when that is the expected type, exactly like the list display
//! (`list[Optional[int64]] xs = [None, 1]`): a bare `T` member is lifted to
//! `Some(T)` and `None` is the tagged none. A member that is not a `T` is still
//! rejected. Host-only.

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

fn main_body(body: &str) -> String {
    format!("def main():\n{body}\n")
}

#[test]
fn issue_repro_type_checks() {
    assert_ok(&main_body(
        "    list[Optional[int64]] xs = [None, 1]\n    set[Optional[int64]] os = {None, 1}\n    print(len(xs), len(os))",
    ));
}

#[test]
fn none_in_any_position() {
    for d in [
        "{None, 1}",
        "{1, None}",
        "{1, None, 2}",
        "{None}",
        "{None, None, 3}",
    ] {
        assert_ok(&main_body(&format!(
            "    set[Optional[int64]] os = {d}\n    print(len(os))"
        )));
    }
}

#[test]
fn values_only_lift_to_optional() {
    assert_ok(&main_body(
        "    set[Optional[int64]] os = {1, 2}\n    print(len(os))",
    ));
}

#[test]
fn str_bool_and_float_payloads() {
    assert_ok(&main_body(
        "    set[Optional[str]] a = {\"a\", None}\n    print(len(a))",
    ));
    assert_ok(&main_body(
        "    set[Optional[bool]] b = {True, None}\n    print(len(b))",
    ));
    assert_ok(&main_body(
        "    set[Optional[float64]] f = {None, 1.5}\n    print(len(f))",
    ));
}

#[test]
fn reassignment_argument_and_return_contexts() {
    assert_ok(
        "def f(set[Optional[int64]] s) -> int64:\n    return len(s)\n\n\
         def g() -> set[Optional[int64]]:\n    return {None, 3}\n\n\
         def main():\n    set[Optional[int64]] os = {1}\n    os = {None, 2}\n    print(f({None, 2}), len(g()), len(os))\n",
    );
}

#[test]
fn a_wrong_payload_member_is_rejected() {
    assert_code(
        &main_body("    set[Optional[int64]] os = {None, \"a\"}"),
        "ZAP4001",
        "set[Optional[int64]]",
    );
    assert_code(
        &main_body("    set[Optional[int64]] os = {1, None, \"a\"}"),
        "ZAP4001",
        "set[Optional[int64]]",
    );
    assert_code(
        &main_body("    set[Optional[str]] os = {None, 1}"),
        "ZAP4001",
        "set[Optional[str]]",
    );
}

#[test]
fn an_optional_member_is_not_rewrapped() {
    // An `Optional[int64]` value is already the element type.
    assert_ok(&main_body(
        "    Optional[int64] v = None\n    set[Optional[int64]] os = {v, 1}\n    print(len(os))",
    ));
}

#[test]
fn membership_and_methods_on_the_display() {
    assert_ok(&main_body(
        "    set[Optional[int64]] os = {None, 1}\n    print(None in os, 1 in os)\n    os.discard(None)\n    os.add(None)",
    ));
}
