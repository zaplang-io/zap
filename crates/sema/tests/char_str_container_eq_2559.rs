//! Containers of `char` and of `str` compare by value (#2559, a follow-up of
//! #2541; decisions/lang/2541-char-str-value-comparison.md).
//!
//! The front end already typed every form below as `bool`; before #2559 the
//! lowering then rejected them with an unlocated ZAP6001 (or folded them to a
//! wrong constant). These tests pin the FRONT END half of the contract: each
//! form is accepted with no diagnostic, so a later sema change cannot start
//! rejecting what the language now defines. The lowering shape is pinned by
//! `crates/ir/tests/char_str_container_eq_2559.rs`, the printed values by the
//! `char_str_container_eq_2559` golden.

use zapc_sema::check_str;

#[track_caller]
fn assert_ok(src: &str) {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    let errs: Vec<_> = terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect();
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

/// `def probe(<params>) -> bool: return <expr>`.
#[track_caller]
fn accepts(params: &str, expr: &str) {
    assert_ok(&format!(
        "def probe({params}) -> bool:\n    return {expr}\n\ndef main():\n    print(1)\n"
    ));
}

#[test]
fn set_equality_and_subset_ordering() {
    for expr in [
        "a == b", "a != b", "b == a", "a < b", "a <= b", "a > b", "a >= b", "b < a",
    ] {
        accepts("set[char] a, set[str] b", expr);
    }
}

#[test]
fn dict_equality_by_keys_and_values() {
    for params in [
        "dict[char, int64] a, dict[str, int64] b",
        "dict[int64, char] a, dict[int64, str] b",
        "dict[char, char] a, dict[str, str] b",
        "dict[str, char] a, dict[char, str] b",
    ] {
        accepts(params, "a == b");
        accepts(params, "b != a");
    }
}

#[test]
fn oset_equality() {
    accepts("oset[char] a, oset[str] b", "a == b");
    accepts("oset[str] a, oset[char] b", "a != b");
}

#[test]
fn fixed_tuple_equality_and_ordering() {
    for expr in [
        "a == b", "a != b", "a < b", "a <= b", "a > b", "a >= b", "b < a",
    ] {
        accepts("tuple[char, int64] a, tuple[str, int64] b", expr);
        accepts("tuple[char, str, char] a, tuple[str, char, str] b", expr);
        accepts(
            "tuple[tuple[char, int64], str] a, tuple[tuple[str, int64], char] b",
            expr,
        );
    }
}

#[test]
fn nested_and_optional_containers() {
    for (params, expr) in [
        ("list[set[char]] a, list[set[str]] b", "a == b"),
        (
            "list[tuple[char, str]] a, list[tuple[str, char]] b",
            "a != b",
        ),
        (
            "set[tuple[char, int64]] a, set[tuple[str, int64]] b",
            "a == b",
        ),
        ("dict[str, set[char]] a, dict[str, set[str]] b", "a == b"),
        ("Optional[set[char]] a, Optional[set[str]] b", "a == b"),
        (
            "Optional[tuple[char, int64]] a, tuple[str, int64] b",
            "a == b",
        ),
        ("Optional[list[char]] a, Optional[list[str]] b", "a != b"),
    ] {
        accepts(params, expr);
    }
}

#[test]
fn membership_of_a_container_of_the_other_text_type() {
    for (params, expr) in [
        ("list[set[char]] a, set[str] b", "b in a"),
        ("list[tuple[char, int64]] a, tuple[str, int64] b", "b in a"),
        (
            "set[tuple[char, int64]] a, tuple[str, int64] b",
            "b not in a",
        ),
        (
            "dict[tuple[char, int64], int64] a, tuple[str, int64] b",
            "b in a",
        ),
        ("list[list[int64]] a, list[int64] b", "b in a"),
    ] {
        accepts(params, expr);
    }
}

#[test]
fn the_golden_type_checks() {
    assert_ok(include_str!(
        "../../../tests/golden/char_str_container_eq_2559.zap"
    ));
}
