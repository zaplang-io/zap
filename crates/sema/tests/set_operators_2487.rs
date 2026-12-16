//! #2487: Python's set operators. `a | b`, `a & b`, `a - b` and `a ^ b` are
//! `union` / `intersection` / `difference` / `symmetric_difference`, typed
//! `set[T]`; `|=` `&=` `-=` `^=` are the in-place forms. Unlike the named
//! methods (which take any iterable), both operands must be sets of the same
//! element type, as in CPython (`{1} | [2]` is a `TypeError` there). A wrong
//! operand is a located `ZAP4014` naming the set operator, never the integer
//! "bitwise operator needs integers" message. Host-only.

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

fn prog(body: &str) -> String {
    format!(
        "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\n\
         def main():\n    set[int64] a = {{1, 2}}\n    set[int64] b = {{2, 3}}\n    \
         set[str] s = {{\"x\"}}\n    list[int64] l = [1]\n{body}\n"
    )
}

#[test]
fn issue_repro_type_checks() {
    assert_ok(&prog(
        "    print(a | b)\n    print(a & b)\n    print(a - b)\n    print(a ^ b)\n    a |= b",
    ));
}

#[test]
fn each_operator_is_typed_set_of_the_element() {
    for op in ["|", "&", "-", "^"] {
        assert_ok(&prog(&format!(
            "    set[int64] r = a {op} b\n    print(len(r))"
        )));
        // The result is a set, not an int: assigning it to an int is rejected.
        assert_code(
            &prog(&format!("    int64 r = a {op} b")),
            "ZAP4001",
            "set[int64]",
        );
    }
}

#[test]
fn every_in_place_form_type_checks() {
    for op in ["|=", "&=", "-=", "^="] {
        assert_ok(&prog(&format!("    a {op} b\n    print(len(a))")));
    }
}

#[test]
fn a_display_operand_adapts_its_literal_members() {
    assert_ok(&prog(
        "    set[int64] r = a | {9}\n    a -= {1}\n    print(len(r))",
    ));
    assert_ok(&prog("    set[int64] r = {9} & a\n    print(len(r))"));
    assert_ok(&prog("    set[str] r = s ^ {\"y\"}\n    print(len(r))"));
}

#[test]
fn str_and_struct_member_sets() {
    assert_ok(&prog(
        "    set[P] p = {P(1)}\n    set[P] q = {P(2)}\n    set[P] r = p | q\n    p &= q\n    print(len(r))",
    ));
    assert_ok(&prog(
        "    set[str] t = {\"y\"}\n    print(len(s - t), len(s ^ t))",
    ));
}

#[test]
fn chained_operators_and_precedence() {
    // `-` binds tighter than `&`, which binds tighter than `^`, then `|`
    // (Python's precedence); every intermediate is a set.
    assert_ok(&prog(
        "    set[int64] r = a | b & a - b ^ a\n    print(len(r))",
    ));
}

#[test]
fn a_set_against_a_list_is_rejected_naming_the_method() {
    for (op, method) in [
        ("|", "union"),
        ("&", "intersection"),
        ("-", "difference"),
        ("^", "symmetric_difference"),
    ] {
        assert_code(
            &prog(&format!("    print(a {op} l)")),
            "ZAP4014",
            &format!("set operator '{op}' needs two sets"),
        );
        assert_code(&prog(&format!("    print(a {op} l)")), "ZAP4014", method);
        // The list on the left is rejected the same way.
        assert_code(
            &prog(&format!("    print(l {op} a)")),
            "ZAP4014",
            &format!("set operator '{op}' needs two sets"),
        );
    }
}

#[test]
fn an_in_place_form_against_a_list_is_rejected() {
    for op in ["|", "&", "-", "^"] {
        assert_code(
            &prog(&format!("    a {op}= l")),
            "ZAP4014",
            &format!("set operator '{op}' needs two sets"),
        );
    }
}

#[test]
fn mismatched_element_types_are_rejected() {
    assert_code(
        &prog("    print(a & s)"),
        "ZAP4014",
        "needs two sets of the same element type, found set[int64] and set[str]",
    );
    assert_code(&prog("    a |= s"), "ZAP4014", "same element type");
}

#[test]
fn a_set_against_a_scalar_is_rejected() {
    assert_code(
        &prog("    print(a | 1)"),
        "ZAP4014",
        "set operator '|' needs two sets",
    );
    assert_code(
        &prog("    print(3 - a)"),
        "ZAP4014",
        "set operator '-' needs two sets",
    );
}

#[test]
fn integer_bitwise_operators_are_unchanged() {
    assert_ok("def main():\n    int64 x = 6\n    print(x | 1, x & 3, x ^ 5, x - 1)\n    x |= 8\n");
    assert_code(
        "def main():\n    list[int64] l = [1]\n    print(l | l)\n",
        "ZAP4014",
        "bitwise operator needs integers",
    );
}

#[test]
fn set_operators_compose_with_comparisons() {
    assert_ok(&prog(
        "    print((a | b) >= a, (a & b) <= b, a - b == {1}, (a ^ b) != a)",
    ));
}
