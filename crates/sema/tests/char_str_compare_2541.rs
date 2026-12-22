//! `char` vs `str` comparison has Python value semantics (#2541,
//! decisions/lang/2541-char-str-value-comparison.md).
//!
//! Indexing or iterating a `str` yields a `char`; Python has no char type, so a
//! `char` compares as the one-codepoint `str` it renders to — in `==`/`!=`,
//! ordering, chains, `in`/`not in` (against a `str` and every container), with
//! `Optional` operands, and as the scrutinee of a `match` with string-literal
//! arms. Before #2541 every such form type-checked but lowered to a constant
//! (or failed lowering), so these tests pin the FRONT END: every form is
//! accepted without a diagnostic. The runtime values are pinned by the
//! `char_str_compare_2541` golden; the lowering shape by
//! `crates/ir/tests/char_str_compare_2541.rs`.
//!
//! The same decision adds ZAP4099: a `match` literal arm whose value can never
//! equal the scrutinee (a `str` literal against an `int`, an `int` literal
//! against a `str`, a non-one-codepoint `str` literal against a `char`, …) is a
//! located compile error rather than a silently dead arm. A `char` against an
//! integer keeps its C-style codepoint comparison and stays accepted.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String, u32, u32)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message, e.span.start, e.span.end))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

/// Assert exactly one `code` diagnostic, located on the source text `at`
/// (its first occurrence at or after the first `match`, else after `def main`),
/// with a message that mentions `needle`.
#[track_caller]
fn assert_located(src: &str, code: &str, at: &str, needle: &str) {
    let errs = sema_errors(src);
    let hits: Vec<_> = errs.iter().filter(|(c, ..)| c == code).collect();
    assert_eq!(hits.len(), 1, "expected exactly one {code}, got: {errs:?}");
    let (_, msg, start, end) = hits[0];
    let body = src
        .find("match ")
        .or_else(|| src.find("def main"))
        .unwrap_or(0);
    let want = body + src[body..].find(at).expect("`at` text is in the source");
    assert_eq!(
        (*start as usize, *end as usize),
        (want, want + at.len()),
        "{code} should be located on `{at}`, got span {start}..{end}: {msg}"
    );
    assert!(
        msg.contains(needle),
        "{code} message should mention `{needle}`: {msg}"
    );
}

/// A `main` body with the common bindings every case uses.
fn prog(body: &str) -> String {
    format!("def main():\n    str s = \"g/b\"\n    auto c = s[1]\n    str t = \"/\"\n{body}\n")
}

// ---- equality ------------------------------------------------------------

#[test]
fn eq_and_ne_with_a_literal_both_orders() {
    for e in [
        "c == \"/\"",
        "\"/\" == c",
        "c != \"/\"",
        "\"/\" != c",
        "s[1] == \"/\"",
        "\"/\" == s[1]",
        "s[-1] != \"b\"",
    ] {
        assert_ok(&prog(&format!("    print({e})")));
    }
}

#[test]
fn eq_and_ne_with_a_non_literal_str() {
    for e in [
        "c == t",
        "t == c",
        "c != t",
        "t != c",
        "c == t + \"\"",
        "c == s[0:1]",
    ] {
        assert_ok(&prog(&format!("    print({e})")));
    }
}

#[test]
fn eq_with_a_multi_codepoint_or_empty_literal_is_plain_value_equality() {
    // Python prints False / True; not a diagnostic for `==` / `!=`.
    for e in [
        "c == \"ab\"",
        "c == \"\"",
        "c != \"ab\"",
        "c != \"\"",
        "c == \"😀😀\"",
    ] {
        assert_ok(&prog(&format!("    print({e})")));
    }
}

#[test]
fn non_ascii_chars_compare_with_str() {
    assert_ok(
        "def main():\n    str w = \"héllo😀\"\n    print(w[1] == \"é\")\n    \
         print(\"😀\" == w[5])\n    print(w[1] < \"😀\")\n    print(w[5] in \"x😀\")\n",
    );
}

#[test]
fn loop_variable_and_comprehension_compare_with_str() {
    assert_ok(&prog(
        "    for ch in s:\n        if ch == \"/\":\n            print(ch)\n    \
         print([x for x in s if x != \"/\"])\n    print(any(x == \"/\" for x in s))\n    \
         print(1 if c == \"/\" else 0)\n    while c != \"/\":\n        break",
    ));
}

// ---- ordering ------------------------------------------------------------

#[test]
fn ordering_both_orders_literal_and_non_literal() {
    for op in ["<", "<=", ">", ">="] {
        for e in [
            format!("c {op} \"z\""),
            format!("\"a\" {op} c"),
            format!("c {op} t"),
            format!("t {op} c"),
            format!("c {op} \"ab\""),
        ] {
            assert_ok(&prog(&format!("    print({e})")));
        }
    }
}

#[test]
fn chained_comparisons_mix_char_and_str() {
    for e in [
        "\"a\" <= c <= \"z\"",
        "\"a\" < c < t",
        "c == \"/\" == t",
        "t <= c < \"z\" != c",
    ] {
        assert_ok(&prog(&format!("    print({e})")));
    }
}

// ---- membership ----------------------------------------------------------

#[test]
fn char_in_str_and_str_in_char() {
    for e in [
        "c in \"a/b\"",
        "c not in \"a/b\"",
        "c in t",
        "c not in t",
        "\"/\" in c",
        "t in c",
        "\"\" not in c",
        "c in c",
    ] {
        assert_ok(&prog(&format!("    print({e})")));
    }
}

#[test]
fn char_in_str_containers_and_str_in_char_containers() {
    assert_ok(&prog(
        "    list[str] ls = [\"/\"]\n    list[char] lc = [c]\n    \
         set[str] ss = {\"/\"}\n    set[char] sc = {c}\n    \
         dict[str, int64] ds = {\"/\": 1}\n    dict[char, int64] dc = {c: 1}\n    \
         print(c in ls, c not in ls, \"/\" in lc, t in lc, t not in lc)\n    \
         print(c in ss, c not in ss, \"/\" in sc, t in sc)\n    \
         print(c in ds, c not in ds, \"/\" in dc, t not in dc)\n    \
         print(c in (\"/\", \"x\"), \"/\" in (c, c))",
    ));
}

#[test]
fn char_in_deque_oset_heap_of_str_and_back() {
    assert_ok(&prog(
        "    deque[str] dq = deque([\"/\"])\n    oset[str] os = oset[str]([\"/\"])\n    \
         heap[str] hp = heap[str]([\"/\"])\n    deque[char] dqc = deque([c])\n    heap[char] hpc = heap[char]([c])\n    \
         oset[char] osc = oset[char]([c])\n    \
         print(c in dq, c in os, c in hp, \"/\" in dqc, \"/\" in osc, \"/\" in hpc, t not in hpc)",
    ));
}

// ---- Optional operands ---------------------------------------------------

#[test]
fn optional_char_and_optional_str_equality() {
    assert_ok(&prog(
        "    Optional[char] oc = c\n    Optional[str] os = t\n    \
         print(oc == \"/\", \"/\" == oc, oc != t, os == c, c == os, os != c)\n    \
         print(oc == os, os != oc)",
    ));
}

#[test]
fn ordering_an_optional_against_the_other_text_type_is_rejected() {
    // An `Optional` orders only against its own payload type (#1368); with a
    // char/str mix the payload must be unwrapped first.
    let src = prog("    Optional[char] oc = c\n    print(oc < \"z\")");
    assert_located(&src, "ZAP4012", "oc < \"z\"", "unwrap");
    let src = prog("    Optional[str] os = t\n    print(c >= os)");
    assert_located(&src, "ZAP4012", "c >= os", "unwrap");
}

// ---- match ---------------------------------------------------------------

#[test]
fn match_char_scrutinee_with_one_codepoint_str_arms() {
    assert_ok(&prog(
        "    match c:\n        case \"/\":\n            print(1)\n        \
         case \"[\" | \"]\":\n            print(2)\n        case \"é\":\n            print(3)\n        \
         case \"😀\" as e:\n            print(e)\n        case _:\n            print(0)",
    ));
}

#[test]
fn match_optional_char_scrutinee_with_str_arm_and_none() {
    assert_ok(&prog(
        "    Optional[char] oc = c\n    match oc:\n        case \"/\":\n            print(1)\n        \
         case None:\n            print(2)\n        case _:\n            print(0)",
    ));
}

#[test]
fn zap4099_match_char_with_a_multi_codepoint_literal() {
    let src = prog("    match c:\n        case \"ab\":\n            print(1)\n        case _:\n            print(0)");
    assert_located(&src, "ZAP4099", "\"ab\"", "char");
}

#[test]
fn zap4099_match_char_with_an_empty_literal() {
    let src = prog("    match c:\n        case \"\":\n            print(1)\n        case _:\n            print(0)");
    assert_located(&src, "ZAP4099", "\"\"", "char");
}

#[test]
fn zap4099_inside_an_or_pattern_and_an_as_pattern() {
    let src = prog(
        "    match c:\n        case \"/\" | \"xy\":\n            print(1)\n        case _:\n            print(0)",
    );
    assert_located(&src, "ZAP4099", "\"xy\"", "char");
    let src = prog(
        "    int64 n = 3\n    match n:\n        case \"3\" as k:\n            print(k)\n        case _:\n            print(0)",
    );
    assert_located(&src, "ZAP4099", "\"3\"", "int64");
}

#[test]
fn zap4099_str_literal_against_a_number_scrutinee() {
    for (decl, ty) in [
        ("int64 n = 1", "int64"),
        ("float64 n = 1.0", "float64"),
        ("bool n = True", "bool"),
        ("uint8 n = uint8(1)", "uint8"),
    ] {
        let src = format!(
            "def main():\n    {decl}\n    match n:\n        case \"a\":\n            print(1)\n        \
             case _:\n            print(0)\n"
        );
        assert_located(&src, "ZAP4099", "\"a\"", ty);
    }
}

#[test]
fn zap4099_number_or_bytes_literal_against_a_str_scrutinee() {
    for lit in ["1", "-1", "2.5", "True", "b\"a\""] {
        let src = format!(
            "def main():\n    str s = \"a\"\n    match s:\n        case {lit}:\n            print(1)\n        \
             case _:\n            print(0)\n"
        );
        assert_located(&src, "ZAP4099", lit, "str");
    }
}

#[test]
fn zap4099_str_literal_against_a_bytes_scrutinee_and_optional_int() {
    let src = "def main():\n    bytes b = b\"a\"\n    match b:\n        case \"a\":\n            print(1)\n        \
               case _:\n            print(0)\n";
    assert_located(src, "ZAP4099", "\"a\"", "bytes");
    let src = "def main():\n    Optional[int64] o = 1\n    match o:\n        case \"a\":\n            print(1)\n        \
               case _:\n            print(0)\n";
    assert_located(src, "ZAP4099", "\"a\"", "int64");
}

#[test]
fn match_literals_of_a_compatible_kind_stay_accepted() {
    // Numbers match numbers (Python `1 == 1.0 == True`), text matches text,
    // bytes match bytes, `None` matches an Optional, and a `char` matches an
    // integer literal by codepoint (C style, the #2541 decision).
    for (decl, lit) in [
        ("int64 n = 1", "1"),
        ("int64 n = 1", "-1"),
        ("int64 n = 1", "1.0"),
        ("int64 n = 1", "True"),
        ("float64 n = 1.0", "1"),
        ("bool n = True", "1"),
        ("str n = \"a\"", "\"a\""),
        ("str n = \"a\"", "\"\""),
        ("str n = \"a\"", "\"abc\""),
        ("bytes n = b\"a\"", "b\"a\""),
        ("Optional[str] n = None", "None"),
        ("Optional[str] n = \"a\"", "\"a\""),
        ("char n = \"a\"[0]", "97"),
    ] {
        assert_ok(&format!(
            "def main():\n    {decl}\n    match n:\n        case {lit}:\n            print(1)\n        \
             case _:\n            print(0)\n"
        ));
    }
}

// ---- char vs int stays C-style (codepoint) --------------------------------

#[test]
fn char_against_an_integer_compares_by_codepoint() {
    for e in [
        "c == 47",
        "47 == c",
        "c != 48",
        "c < 100",
        "c >= 32",
        "c == int32(47)",
        "ord(c) == 47",
        "c == chr(47)",
    ] {
        assert_ok(&prog(&format!("    print({e})")));
    }
}
