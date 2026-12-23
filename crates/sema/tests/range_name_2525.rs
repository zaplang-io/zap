//! `range` is an ordinary name, not a reserved keyword (#2525). It can name a
//! method, interface method, field, parameter, keyword label, pattern label,
//! module alias or variable, while the built-in `range(...)`, the `range` type
//! and the `@range(...)` field decorator keep their meaning. The parser side is
//! pinned in crates/syntax/tests/close_range_names_2525.rs.

use zapc_sema::check_str;

#[track_caller]
fn assert_ok(src: &str) {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    assert!(terrs.is_empty(), "unexpected sema errors: {terrs:?}");
}

#[track_caller]
fn assert_err(src: &str, needle: &str) {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    assert!(
        terrs.iter().any(|e| format!("{e:?}").contains(needle)),
        "expected a sema error containing {needle:?}, got {terrs:?}"
    );
}

#[test]
fn struct_declares_and_calls_range() {
    assert_ok(
        "struct Ruler:\n    int64 length\n\n    def range(self) -> int64:\n        return self.length * 2\n\ndef main():\n    auto r = Ruler(length=5)\n    int64 n = r.range()\n",
    );
}

#[test]
fn interface_method_named_range_is_satisfied() {
    assert_ok(
        "interface Spanned:\n    def range(self) -> int64\n\nstruct Ruler:\n    int64 length\n\n    def range(self) -> int64:\n        return self.length\n\ndef describe(Spanned s) -> int64:\n    return s.range()\n\ndef main():\n    int64 n = describe(Ruler(length=3))\n",
    );
}

#[test]
fn range_method_result_is_typed() {
    assert_err(
        "struct Ruler:\n    int64 length\n\n    def range(self) -> int64:\n        return self.length\n\ndef main():\n    str s = Ruler(length=3).range()\n",
        "ZAP4001",
    );
}

#[test]
fn range_as_field_parameter_label_and_pattern_label() {
    assert_ok(
        "struct Window:\n    int64 width\n    int64 range = 0\n\ndef widen(int64 lo, int64 range = 3) -> int64:\n    return lo + range\n\ndef main():\n    auto w = Window(width=7, range=2)\n    int64 a = w.range\n    int64 b = widen(1, range=a)\n    match w:\n        case Window(range=2):\n            pass\n        case _:\n            pass\n",
    );
}

#[test]
fn range_field_is_typed() {
    assert_err(
        "struct Window:\n    int64 range\n\ndef main():\n    auto w = Window(range=\"x\")\n",
        "ZAP4",
    );
}

#[test]
fn range_keyword_label_is_bound_like_any_label() {
    // An unknown label is still reported, so the label really is `range`.
    assert_err(
        "def widen(int64 lo, int64 span = 3) -> int64:\n    return lo + span\n\ndef main():\n    int64 n = widen(1, range=2)\n",
        "range",
    );
}

#[test]
fn builtin_range_call_and_type_are_unchanged() {
    assert_ok(
        "def main():\n    range r = range(1, 10, 3)\n    int64 n = len(r)\n    for i in range(4):\n        print(i)\n    Optional[range] o = None\n    list[range] rs = [range(2), range(3)]\n",
    );
}

#[test]
fn builtin_range_type_still_rejects_other_values() {
    assert_err("def main():\n    range r = \"x\"\n", "ZAP4001");
}

#[test]
fn range_field_decorator_is_unchanged() {
    assert_ok(
        "struct Window:\n    @range(min=0, max=100)\n    int64 width\n    int64 range = 0\n\ndef main():\n    auto w = Window(width=7)\n",
    );
    assert_err(
        "struct Window:\n    @range(0, 100)\n    int64 width\n\ndef main():\n    auto w = Window(width=7)\n",
        "ZAP5039",
    );
}

#[test]
fn local_named_range_hides_the_builtin_call() {
    // A local shadows the built-in, as in Python (#2458,
    // decisions/lang/2458-program-names-shadow-builtins.md): `range(range)`
    // calls the `int64` local, which is not callable. This test pinned the
    // opposite (the built-in won) before #2458.
    assert_err(
        "def main():\n    int64 range = 3\n    int64 total = 0\n    for i in range(range):\n        total += i\n",
        "ZAP4100",
    );
}

#[test]
fn module_alias_named_range() {
    assert_ok("import math as range\n\ndef main():\n    int64 g = range.gcd(12, 18)\n    auto r = range(3)\n");
}
