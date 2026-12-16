//! #2494: PEP 584 dict merge. `a | b` is a new dict (a's entries, then b's,
//! the right side winning on a shared key); both operands must be dicts whose
//! key and value types store as `a`'s. `a |= b` updates `a` in place from a
//! dict or any iterable of `(key, value)` pairs. Anything else is ZAP4014.
//! Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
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
        "def main():\n    dict[str, int64] a = {{\"a\": 1}}\n    dict[str, int64] b = {{\"a\": 9}}\n{body}\n"
    )
}

#[test]
fn issue_repro_type_checks() {
    assert_ok(&prog("    print(a | {\"b\": 2})\n    a |= {\"c\": 3}"));
}

#[test]
fn merge_result_is_the_left_dict_type() {
    assert_ok(&prog(
        "    dict[str, int64] m = a | b\n    dict[str, int64] e = a | {}\n    \
         dict[str, int64] n = {} | a\n    print(m, e, n, len(a | b | {\"z\": 0}))",
    ));
}

#[test]
fn ior_accepts_a_dict_and_iterables_of_pairs() {
    assert_ok(&prog(
        "    a |= b\n    a |= {}\n    a |= [(\"d\", 4)]\n    a |= ((\"e\", 5), (\"f\", 6))\n    \
         list[(str, int64)] ps = [(\"g\", 7)]\n    a |= ps\n    a |= {(\"h\", 8)}\n    print(a)",
    ));
}

#[test]
fn mismatched_operands_are_rejected() {
    for rhs in ["{\"x\": \"y\"}", "{1: 1}", "3", "[(\"a\", 1)]"] {
        assert_code(
            &prog(&format!("    print(a | {rhs})")),
            "ZAP4014",
            "dict merge '|'",
        );
    }
    // A set operand reports the set operator (a dict is not a set either).
    assert_code(
        &prog("    print(a | {\"a\"})"),
        "ZAP4014",
        "set operator '|'",
    );
    assert_code(&prog("    print(3 | a)"), "ZAP4014", "dict merge '|'");
}

#[test]
fn merge_does_not_reinterpret_values() {
    // #2493: `b`'s int64 values are not stored as float64.
    assert_code(
        &prog("    dict[str, float64] f = {\"q\": 1.0}\n    print(f | a)"),
        "ZAP4014",
        "dict merge '|'",
    );
    assert_code(
        &prog("    dict[str, Optional[int64]] o = {\"q\": None}\n    o |= a"),
        "ZAP4014",
        "dict merge '|'",
    );
}

#[test]
fn ior_rejects_non_pairs() {
    for rhs in [
        "5",
        "[1, 2]",
        "[(\"a\", \"b\")]",
        "[(1, 2)]",
        "[(\"a\", 1, 2)]",
        "\"ab\"",
    ] {
        assert_code(&prog(&format!("    a |= {rhs}")), "ZAP4014", "dict '|='");
    }
}

#[test]
fn other_bitwise_operators_on_dicts_stay_errors() {
    for op in ["&", "^", "-"] {
        let errs = sema_errors(&prog(&format!("    print(a {op} b)")));
        assert!(!errs.is_empty(), "dict {op} dict should be rejected");
    }
}
