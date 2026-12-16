//! #2468: the implicit `Some(T)` lift (#1265) accepts only a value coercible to
//! the payload `T`. Before #2468 any bare (non-`Optional`) value was admitted
//! into an `Optional[T]` — `opt("x")` for `Optional[int64] m`, `opt(m="x")`, and
//! `Optional[int64] z = "w"` all type-checked, and lowering stored the `str`
//! pointer as the `int64` payload. Now every position reports the same
//! diagnostic the unwrapped `T` slot would. Host-only sema checks.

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

/// Assert an error `code` whose message names both `found` and `want`, located
/// at the first occurrence of `at`.
#[track_caller]
fn assert_rejected(src: &str, code: &str, found: &str, want: &str, at: &str) {
    let errs = sema_errors(src);
    let start = src.find(at).expect("anchor");
    assert!(
        errs.iter()
            .any(|(c, m, s)| c == code && m.contains(found) && m.contains(want) && *s == start),
        "expected {code} naming {found} / {want} at {at:?}, got: {errs:?}"
    );
}

const LIB: &str = "\
def opt(Optional[int64] m = None) -> int64:
    return 1

struct P:
    Optional[int64] m

struct Q:
    int64 n

    def take(self, Optional[int64] m) -> int64:
        return 1

";

#[test]
fn str_into_optional_int_positional_argument() {
    let src = format!("{LIB}def main():\n    print(opt(\"x\"))\n");
    assert_rejected(&src, "ZAP4021", "str", "Optional[int64]", "\"x\")");
}

#[test]
fn str_into_optional_int_keyword_argument() {
    let src = format!("{LIB}def main():\n    print(opt(m=\"x\"))\n");
    assert_rejected(&src, "ZAP4022", "str", "Optional[int64]", "\"x\")");
}

#[test]
fn str_into_optional_int_binding() {
    let src = format!("{LIB}def main():\n    Optional[int64] z = \"w\"\n    print(z)\n");
    assert_rejected(&src, "ZAP4001", "str", "Optional[int64]", "\"w\"");
}

#[test]
fn str_into_optional_int_return() {
    let src = "def r() -> Optional[int64]:\n    return \"s\"\n\ndef main():\n    print(r())\n";
    assert_rejected(src, "ZAP4003", "str", "Optional[int64]", "\"s\"");
}

#[test]
fn str_into_optional_int_struct_field() {
    let src = format!("{LIB}def main():\n    P p = P(m=\"q\")\n    print(p.m)\n");
    assert_rejected(&src, "ZAP4064", "str", "Optional[int64]", "\"q\"");
}

#[test]
fn str_into_optional_int_method_argument() {
    let src = format!("{LIB}def main():\n    print(Q(1).take(\"q\"))\n");
    assert_rejected(&src, "ZAP4021", "str", "Optional[int64]", "\"q\")");
}

#[test]
fn str_into_optional_int_list_element() {
    let errs = sema_errors("def main():\n    list[Optional[int64]] xs = [\"a\"]\n    print(xs)\n");
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4001"), "{errs:?}");
}

#[test]
fn float_and_narrowing_int_into_optional_int_are_rejected() {
    let errs = sema_errors("def main():\n    Optional[int64] d = 1.5\n    print(d)\n");
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4001"), "{errs:?}");
    let errs =
        sema_errors("def main():\n    int64 n = 5\n    Optional[int32] x = n\n    print(x)\n");
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4001"), "{errs:?}");
}

#[test]
fn bigint_into_fixed_width_optional_is_still_rejected() {
    // The locked #1379 reject now follows from the same rule.
    let errs = sema_errors(
        "def main():\n    bigint g = 9223372036854775808\n    Optional[int64] x = g\n    print(x)\n",
    );
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4001"), "{errs:?}");
}

#[test]
fn coercible_payloads_still_lift() {
    assert_ok(&format!(
        "{LIB}def main():\n    print(opt(5))\n    print(opt(m=5))\n    print(opt())\n    print(opt(None))\n    int32 n = 3\n    Optional[int64] a = n\n    Optional[float64] b = 5\n    Optional[str] c = \"x\"\n    Optional[int64] d = Optional.Some(4)\n    Optional[int64] e = None\n    P p = P(m=7)\n    list[Optional[int64]] xs = [1, None]\n    print(a, b, c, d, e, p.m, xs, Q(1).take(9))\n"
    ));
}

#[test]
fn bare_optional_annotation_still_takes_anything() {
    // A payload-less `Optional` is the wildcard (`Unknown` payload).
    assert_ok("def f(Optional m) -> int64:\n    return 1\n\ndef main():\n    print(f(\"x\"))\n    print(f(1))\n");
}

#[test]
fn optional_to_optional_payload_rule_is_unchanged() {
    // An `Optional[U]` value still flows by the payload-identity rule (#1452),
    // not by re-wrapping.
    let errs = sema_errors(
        "def main():\n    Optional[str] s = \"x\"\n    Optional[int64] x = s\n    print(x)\n",
    );
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4001"), "{errs:?}");
}

#[test]
fn struct_and_enum_payloads_lift_only_their_own_type() {
    assert_ok(
        "struct A:\n    int64 n\n\ndef main():\n    Optional[A] a = A(1)\n    print(a.is_some())\n",
    );
    let errs = sema_errors(
        "struct A:\n    int64 n\n\nstruct B:\n    int64 n\n\ndef main():\n    Optional[A] a = B(1)\n    print(a.is_some())\n",
    );
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4001"), "{errs:?}");
}
